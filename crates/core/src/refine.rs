//! Putting a list of results in the order the person asked for, and narrowing it.
//!
//! A search comes back best match first (`rank`). Someone choosing among many wants
//! other orders too: what most people use, what costs least. Those are decided
//! here, from what each source said of the app, so that every layout shows the
//! same order.

use crate::model::{AppSummary, SourceKind};

/// The order results are shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    /// As the search ranked them.
    #[default]
    Best,
    /// What the most people rated, starred or downloaded first.
    Popular,
    /// What costs least first. What costs nothing leads.
    Cheapest,
    /// What costs most first.
    Dearest,
}

impl Order {
    pub fn from_number(number: i32) -> Order {
        match number {
            1 => Order::Popular,
            2 => Order::Cheapest,
            3 => Order::Dearest,
            _ => Order::Best,
        }
    }
}

/// Does this source sell things? One that does not gives everything away, and an
/// app of its without a price costs nothing.
fn sells(source: SourceKind) -> bool {
    matches!(source, SourceKind::Steam | SourceKind::Gog | SourceKind::MicrosoftStore | SourceKind::MacAppStore)
}

/// What an app costs, in hundredths of whatever money its store named. `None`
/// where a store that sells things did not say.
pub fn cost(app: &AppSummary) -> Option<u64> {
    let Some(text) = app.price.as_deref().map(str::trim).filter(|text| !text.is_empty()) else {
        return (!sells(app.id.source)).then_some(0);
    };
    let figures: String = text.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
    if !figures.chars().any(|c| c.is_ascii_digit()) {
        // "Free", "Free to play", in words.
        return Some(0);
    }
    // The last mark with one or two figures after it is the decimal one ("17,99",
    // "1,299.5"); any other only groups thousands ("1.299").
    let (whole, part) = match figures.rfind(['.', ',']) {
        Some(at) if (1..=2).contains(&(figures.len() - at - 1)) => (&figures[..at], &figures[at + 1..]),
        _ => (figures.as_str(), ""),
    };
    let whole: u64 = whole.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
    let part: u64 = format!("{part:0<2}").parse().unwrap_or(0);
    Some(whole.saturating_mul(100).saturating_add(part))
}

/// How many people rated, starred or downloaded it: the largest count a source
/// gave. Counts from different sources are not the same thing, but a million is
/// more than three hundred wherever it was counted.
pub fn following(app: &AppSummary) -> u64 {
    let rated = app.rating.map(|rating| u64::from(rating.count)).unwrap_or(0);
    app.popularity.unwrap_or(0).max(app.downloads.unwrap_or(0)).max(rated)
}

/// The results in the order asked for, and only the free ones where asked. Equals
/// keep the order they came in, which is the search's own.
pub fn arrange(mut apps: Vec<AppSummary>, order: Order, free_only: bool) -> Vec<AppSummary> {
    if free_only {
        apps.retain(|app| cost(app) == Some(0));
    }
    match order {
        Order::Best => {}
        Order::Popular => apps.sort_by_key(|app| std::cmp::Reverse(following(app))),
        // Where a store did not name a price, the app comes after all that have one.
        Order::Cheapest => apps.sort_by_key(|app| cost(app).unwrap_or(u64::MAX)),
        Order::Dearest => {
            apps.sort_by_key(|app| std::cmp::Reverse(cost(app).map_or(-1, |c| c.min(i64::MAX as u64) as i64)))
        }
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppId, Rating};

    fn app(id: &str, price: Option<&str>, following: Option<u64>) -> AppSummary {
        let mut app = AppSummary::new(AppId::parse(id).unwrap(), id.to_string());
        app.price = price.map(str::to_string);
        app.popularity = following;
        app
    }

    #[test]
    fn prices_are_read_however_they_are_written() {
        let cost_of = |price: &str| cost(&app("steam:1", Some(price), None));
        assert_eq!(cost_of("$17.99"), Some(1799));
        assert_eq!(cost_of("17,99€"), Some(1799));
        assert_eq!(cost_of("CDN$ 1,299.50"), Some(129_950));
        assert_eq!(cost_of("1.299 kr"), Some(129_900));
        assert_eq!(cost_of("¥ 6200"), Some(620_000));
        assert_eq!(cost_of("$5"), Some(500));
        assert_eq!(cost_of("Free"), Some(0));
        assert_eq!(cost_of("Free to Play"), Some(0));
        // A store that sells things and names no price has not said; a source that
        // gives everything away has nothing to say.
        assert_eq!(cost(&app("gog:1", None, None)), None);
        assert_eq!(cost(&app("flathub:org.example.App", None, None)), Some(0));
    }

    #[test]
    fn results_are_put_in_the_order_asked_for() {
        let found = || {
            vec![
                app("gog:1", Some("$9.99"), Some(300)),
                app("steam:2", Some("$59.99"), Some(1_000_000)),
                app("github:a/b", None, Some(4_000)),
                app("steam:3", None, None),
                app("steam:4", Some("Free"), Some(20)),
            ]
        };
        let ids = |apps: Vec<AppSummary>| apps.iter().map(|app| app.id.key.clone()).collect::<Vec<_>>();
        assert_eq!(ids(arrange(found(), Order::Best, false)), ["1", "2", "a/b", "3", "4"]);
        assert_eq!(ids(arrange(found(), Order::Popular, false)), ["2", "a/b", "1", "4", "3"]);
        // Free things first, in the order the search gave them; no price named, last.
        assert_eq!(ids(arrange(found(), Order::Cheapest, false)), ["a/b", "4", "1", "2", "3"]);
        assert_eq!(ids(arrange(found(), Order::Dearest, false)), ["2", "1", "a/b", "4", "3"]);
        assert_eq!(ids(arrange(found(), Order::Popular, true)), ["a/b", "4"]);
        // A count of ratings stands in where nothing else was counted.
        let mut rated = app("gog:9", None, None);
        rated.rating = Some(Rating { stars: 4.0, count: 77, spread: [0; 5] });
        assert_eq!(following(&rated), 77);
        assert_eq!(Order::from_number(2), Order::Cheapest);
        assert_eq!(Order::from_number(9), Order::Best);
    }
}
