//! Where apps come from. Adding a store (GitLab, Codeberg/Forgejo, F-Droid, Flathub,
//! winget, ...) means implementing [`Source`]; nothing else in the app changes.

pub mod appstore;
pub mod apt_pin;
pub mod aur;
pub mod fdroid;
pub mod flathub;
pub mod forgejo;
pub mod github;
pub mod gitlab;
pub mod gog;
pub mod homebrew;
pub mod msstore;
pub mod own;
pub mod play;
pub mod recipes;
pub mod snap;
pub mod steam;
pub mod system;
pub mod torrent;
pub mod web;
pub mod winget;
pub mod winget_index;

use crate::error::Result;
use crate::model::{AppSummary, Release, SourceKind};
use crate::platform::Platform;

/// A store's list of results read one by one, keeping each that can be read: one
/// item in a shape the store has changed costs that item, not the whole answer
/// (Steam once changed a field's type in a single game, and every search failed).
pub(crate) fn each<'de, D, T>(answer: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    use serde::Deserialize;
    let items = Vec::<serde_json::Value>::deserialize(answer)?;
    Ok(items.into_iter().filter_map(|item| serde_json::from_value(item).ok()).collect())
}

/// A field a store sends as `null` where it has nothing, read as nothing: the empty
/// list or text, not a failure of the whole answer. (Flathub does for an add-on,
/// which has no categories and no pictures, and the add-on's page would not load.)
pub(crate) fn or_nothing<'de, D, T>(answer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    use serde::Deserialize;
    Ok(Option::<T>::deserialize(answer)?.unwrap_or_default())
}

/// An app found on the device, as the source that looks after it knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnDevice {
    pub key: String,
    /// The name the app menu shows it under.
    pub name: String,
    /// False for one the source no longer lists, which came from somewhere else (on
    /// Arch, the AUR).
    pub offered: bool,
    /// The app-menu entry that says how it is started, where there is one.
    pub entry: Option<std::path::PathBuf>,
}

/// Several lists taken in turn, one from each until all are used up: a source's two
/// lists of one kind ("ENTERTAINMENT" and "VIDEO_PLAYERS") read as one.
pub(crate) fn in_turn<T>(mut lists: Vec<std::vec::IntoIter<T>>) -> impl Iterator<Item = T> {
    let mut at = 0;
    std::iter::from_fn(move || {
        for _ in 0..lists.len() {
            let i = at % lists.len();
            at += 1;
            if let Some(item) = lists[i].next() {
                return Some(item);
            }
        }
        None
    })
}

/// A source's apps of one kind, and what their order is.
#[derive(Debug, Clone)]
pub struct Browsed {
    /// "Popular on Flathub", "Top sellers on Steam": the order, and whose it is.
    pub order: String,
    pub apps: Vec<AppSummary>,
}

pub trait Source: Send + Sync {
    fn kind(&self) -> SourceKind;

    /// Names of what is on the device that this source would know as its own (a
    /// distribution's installed packages). Empty for sources that cannot tell.
    fn installed_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// The installed things of this source that are apps a person opens. Empty for
    /// sources that cannot tell.
    fn installed_apps(&self) -> Vec<OnDevice> {
        Vec::new()
    }

    /// Is this source relevant on that machine at all? (The AUR only on Arch.)
    fn available_on(&self, platform: &Platform) -> bool;

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>>;

    /// What its build script downloads from and runs, for a package that is built
    /// on this computer (see `guard`). `None` for everything else.
    fn build(&self, _key: &str) -> Option<crate::guard::Build> {
        None
    }

    /// What the source files this app under, in its own words: categories, topics,
    /// keywords, genres. Empty where it says nothing of the kind.
    fn tags(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }

    /// Other apps the source files under the same kind as this one, most used
    /// first: what someone weighing this app might choose instead. Empty for a
    /// source that does not say what kind of thing an app is.
    fn similar(&self, _key: &str, _limit: usize) -> Vec<AppSummary> {
        Vec::new()
    }

    /// What this source files under a kind of app (a category's key), or under a kind
    /// of game (`game`, a key of `categories::GAME_KINDS`, with `key` "games"), in its
    /// own order, and in a few words what that order is ("Popular on Flathub"). `None`
    /// where it cannot list a kind, or has nothing of this one.
    fn browse(&self, _key: &str, _game: Option<&str>, _limit: usize) -> Option<Browsed> {
        None
    }

    /// Could `browse` find anything of this kind, as far as can be told without asking
    /// anyone? Decides which categories are offered, so it has to be quick.
    fn lists_kind(&self, _key: &str) -> bool {
        false
    }

    fn summary(&self, key: &str) -> Result<AppSummary>;

    /// What each of these costs now, for a watch on prices: the key, the price as the
    /// store words it, and the cut, for each the store answered for. A key left out
    /// was not answered (which is not "not on sale"). Stores that sell things ask only
    /// for prices, many at once; this asks for each one's summary.
    fn prices(&self, keys: &[String]) -> Vec<(String, Option<String>, Option<crate::model::Discount>)> {
        keys.iter()
            .filter_map(|key| {
                let app = self.summary(key).ok()?;
                Some((key.clone(), app.price, app.discount))
            })
            .collect()
    }

    /// What these are called, for those the store knows: each key with its name. A
    /// key left out was not answered. Stores that can say many at once do; this asks
    /// for each one's summary.
    fn names(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), self.summary(key).ok()?.name))).collect()
    }

    /// Newest first.
    fn releases(&self, key: &str) -> Result<Vec<Release>>;

    /// When every search hit is installable wherever the source is available, and
    /// already carries its version, return what would be installed (e.g. "AUR
    /// package"). The catalog then skips the per-hit release lookup: one request per
    /// search instead of one per result.
    fn search_hits_are_final(&self) -> Option<&'static str> {
        None
    }

    /// Get ready for searching, apart from any search: what a search would otherwise
    /// wait for (winget's index) is fetched now. Returns at once.
    fn warm_up(&self) {}

    /// The project's own description of itself (its README), as Markdown, when the
    /// source has one. Costs a request, so it is asked for separately from details.
    fn about(&self, _key: &str) -> Result<Option<String>> {
        Ok(None)
    }

    /// What the app's makers have written lately for the people who use it, newest
    /// first (a game's announcements on Steam). Empty where the source has no such
    /// thing, which is most of them.
    fn news(&self, _key: &str) -> Vec<crate::model::News> {
        Vec::new()
    }

    /// What there is to add to an app, as the store lists it: each an entry of its
    /// own, whose page is opened like any other. A game's DLC, with its name and
    /// price; on Flathub an app's add-ons (another Proton for Steam, a plugin), which
    /// cost nothing. Empty for anything that has none.
    fn add_ons(&self, _key: &str) -> Vec<AppSummary> {
        Vec::new()
    }

    /// The game or app this is an add-on to, when it is one: it is of no use
    /// without it.
    fn add_on_to(&self, _key: &str) -> Option<AppSummary> {
        None
    }

    /// Videos the source publishes for the app (Steam's trailers).
    fn videos(&self, _key: &str) -> Vec<crate::model::Video> {
        Vec::new()
    }

    /// The newest version the source has of each of these, for the ones it knows.
    /// One at a time unless the source can be asked about several at once.
    fn versions(&self, keys: &[String]) -> Vec<(String, String)> {
        keys.iter().filter_map(|key| Some((key.clone(), self.summary(key).ok()?.version?))).collect()
    }

    /// What the source says of this one app's safety, beyond what holds for
    /// everything it carries (the files a Flatpak asks to reach).
    fn safety(&self, _key: &str) -> Vec<crate::safety::Fact> {
        Vec::new()
    }

    /// Addresses of screenshots the source itself publishes for the app.
    fn pictures(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }

    /// For sources made of several named places (repositories): their names.
    /// Ready-made lists the source keeps (most popular, trending, ...), each with a title.
    /// Fetched over the network; a source without any returns nothing.
    fn collections(&self, _limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        Vec::new()
    }

    /// More such lists, which cost enough to fetch (megabytes) that they are asked for
    /// only once the person has come to where they would be shown: the end of the
    /// home page. Nothing by default.
    fn later_collections(&self, _limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        Vec::new()
    }

    /// One of those lists by its title, as long as the source can make it: a category
    /// to browse in full, where [`Source::collections`] gives a home page's few.
    fn collection(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        self.collections(limit).into_iter().find(|(name, _)| name == title).map(|(_, apps)| apps).unwrap_or_default()
    }

    /// What people wrote about the app at this source, the most helpful first, where
    /// the source publishes that. Costs a request.
    fn reviews(&self, _key: &str) -> Vec<crate::ratings::Review> {
        Vec::new()
    }

    /// The same for someone who reads `language` (one of Crumpet Store's, by its code):
    /// reviews in that language first, where the source can be asked for them, and
    /// in English to fill up where there are few. A source that cannot tell gives
    /// what it has.
    fn reviews_in(&self, key: &str, _language: &str) -> Vec<crate::ratings::Review> {
        self.reviews(key)
    }

    fn origins(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Add up per-file download counts. `None` when no file has one, which is "not
/// counted here" and must not be read as "never downloaded".
pub(crate) fn counted(counts: impl Iterator<Item = Option<u64>>) -> Option<u64> {
    let known: Vec<u64> = counts.flatten().collect();
    (!known.is_empty()).then(|| known.iter().sum())
}

#[cfg(test)]
mod each_tests {
    #[test]
    fn lists_taken_in_turn_give_one_from_each_until_all_are_used_up() {
        let lists = vec![vec![1, 2, 3].into_iter(), vec![].into_iter(), vec![10, 20].into_iter()];
        assert_eq!(super::in_turn(lists).collect::<Vec<i32>>(), [1, 10, 2, 20, 3]);
    }

    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Found {
        #[serde(default, deserialize_with = "super::each")]
        items: Vec<Item>,
    }

    #[derive(Deserialize)]
    struct Item {
        name: String,
        size: u64,
    }

    #[test]
    fn one_result_in_a_changed_shape_costs_that_result_only() {
        let answer = r#"{"items": [{"name": "a", "size": 1}, {"name": "b", "size": "big"}, {"name": "c", "size": 3}]}"#;
        let found: Found = serde_json::from_str(answer).unwrap();
        let names: Vec<&str> = found.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["a", "c"]);
        assert_eq!(found.items.iter().map(|item| item.size).sum::<u64>(), 4);
        // Not a list at all is still an answer that cannot be read.
        assert!(serde_json::from_str::<Found>(r#"{"items": "nothing"}"#).is_err());
    }
}
