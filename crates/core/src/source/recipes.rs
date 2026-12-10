//! Apps fetched from their makers' websites, each by following a recipe.
//!
//! The recipes come from three places. The shared list is fetched from the public
//! repository where people send theirs (see [`crate::recipe`]). The list bundled with
//! this version of Crumpet Store stands in when that cannot be fetched. And the person's own
//! folder holds recipes they are writing or keep to themselves, which win over a
//! shared one of the same id so that a mended recipe can be tried before it is sent.

use super::Source;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::Platform;
use crate::recipe::{self, Recipe};
use std::sync::Arc;

pub struct Recipes {
    http: Arc<dyn Http>,
    /// Where the shared list is fetched from. `None` to use only what is bundled.
    shared: Option<String>,
    own: Vec<Recipe>,
}

impl Recipes {
    pub fn new(http: Arc<dyn Http>) -> Recipes {
        Recipes { http, shared: Some(recipe::SHARED.to_string()), own: Vec::new() }
    }

    /// Fetch the shared list from another address, or not at all.
    pub fn shared_at(mut self, address: Option<String>) -> Recipes {
        self.shared = address;
        self
    }

    /// Add the person's own recipes.
    pub fn with_own(mut self, own: Vec<Recipe>) -> Recipes {
        self.own = own;
        self
    }

    /// Every recipe in use: the person's own, then the shared ones they do not replace.
    pub fn all(&self) -> Vec<Recipe> {
        // A list that cannot be fetched, or that is not a list, must not empty the
        // store: what came with Crumpet Store is used instead, and is added to one that is.
        let shared = self
            .shared
            .as_deref()
            .and_then(|address| crate::moved::get(self.http.as_ref(), address).ok())
            .and_then(|text| recipe::shelf(&text))
            .map(recipe::with_bundled)
            .unwrap_or_else(recipe::bundled);
        let mut all = self.own.clone();
        all.extend(shared.into_iter().filter(|one| !self.own.iter().any(|mine| mine.id == one.id)));
        all
    }

    fn find(&self, key: &str) -> Result<Recipe> {
        self.all()
            .into_iter()
            .find(|recipe| recipe.id == key)
            .ok_or_else(|| Error::NotFound(format!("There is no recipe for “{key}” any more.")))
    }

    fn summary_of(&self, recipe: &Recipe) -> AppSummary {
        summary_of(recipe)
    }
}

/// The connection a recipe is followed over, noting the first time the website
/// could not be reached or was in trouble of its own (as opposed to answering
/// with something the recipe could not read).
struct Watching<'a> {
    inner: &'a dyn Http,
    trouble: std::sync::Mutex<Option<String>>,
}

impl Watching<'_> {
    fn note<T>(&self, answer: Result<T>) -> Result<T> {
        if let Err(e @ (Error::Network(_) | Error::RateLimited { .. } | Error::Status { code: 429 | 500..=599, .. })) =
            &answer
        {
            self.trouble.lock().unwrap().get_or_insert_with(|| e.to_string());
        }
        answer
    }
}

impl Http for Watching<'_> {
    fn get(&self, url: &str) -> Result<String> {
        self.note(self.inner.get(url))
    }
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        self.note(self.inner.get_landed(url))
    }
    fn lands_at(&self, url: &str) -> Result<String> {
        self.note(self.inner.lands_at(url))
    }
    fn download(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.note(self.inner.download(url, dest, progress))
    }
}

/// A recipe as a card and a page show it.
pub fn summary_of(recipe: &Recipe) -> AppSummary {
    let mut summary = AppSummary::new(AppId::new(SourceKind::Recipe, recipe.id.clone()), recipe.name.trim());
    summary.summary = recipe.summary.trim().to_string();
    summary.author = recipe.author.trim().to_string();
    summary.homepage = recipe.homepage.clone();
    summary.license = recipe.license.clone();
    summary.categories =
        recipe.category.as_deref().and_then(crate::categories::find).map(|c| vec![c.key]).unwrap_or_default();
    summary.icon_url = recipe.icon.clone();
    // The maker's site, for the app's page and its tile: it is where the files
    // come from, which is what the person is trusting.
    summary.origin = recipe::host_of(&recipe.homepage).map(|host| host.trim_start_matches("www.").to_string());
    summary
}

impl Source for Recipes {
    fn kind(&self) -> SourceKind {
        SourceKind::Recipe
    }

    fn available_on(&self, _platform: &Platform) -> bool {
        true
    }

    /// The recipes filed under a category, by its name.
    fn collection(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        let all = self.all();
        let filed = all.iter().filter(|recipe| recipe.category.as_deref() == Some(title));
        filed.take(limit.max(1)).map(|recipe| self.summary_of(recipe)).collect()
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<AppSummary> = self
            .all()
            .iter()
            .filter(|recipe| {
                let text = format!("{} {} {} {}", recipe.name, recipe.id, recipe.summary, recipe.author).to_lowercase();
                !words.is_empty() && words.iter().all(|word| text.contains(word.as_str()))
            })
            .map(|recipe| self.summary_of(recipe))
            .collect();
        hits.truncate(limit.max(1));
        Ok(hits)
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        Ok(self.summary_of(&self.find(key)?))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let recipe = self.find(key)?;
        // Why it failed is for whoever mends the recipe (`crumpet-fetch recipe check`
        // prints it); the person is told what it means for them.
        // Not reaching the website is not the recipe's fault: only what the site
        // answered and the recipe could not read is. What went wrong on the way is
        // noted as the recipe is followed, and said instead where there was such.
        let watching = Watching { inner: self.http.as_ref(), trouble: std::sync::Mutex::new(None) };
        let found = recipe.run(&watching).map_err(|_| match watching.trouble.lock().unwrap().take() {
            Some(trouble) => Error::Network(trouble),
            None => Error::Parse(format!(
                "{} could not be found on its maker's website, which may have changed. Its recipe needs mending.",
                recipe.name
            )),
        })?;
        Ok(vec![Release {
            version: found.version,
            // A website seldom says when, and nothing here depends on it.
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: found
                .files
                .into_iter()
                .map(|file| Asset {
                    name: file.name,
                    size: 0,
                    url: file.url,
                    digest: file.sha256.map(|hex| format!("sha256:{hex}")),
                    info: None,
                })
                .collect(),
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::tests::{tide_web, TIDE};

    const SHARED: &str = "https://lists.example/index.json";

    #[test]
    fn apps_with_a_recipe_are_found_and_their_files_come_from_the_makers_site() {
        let mut web = tide_web();
        let list: &'static str = Box::leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE} ] }}"#).into_boxed_str());
        web.pages.insert(SHARED, list);
        let recipes = Recipes::new(Arc::new(web)).shared_at(Some(SHARED.into()));
        let hits = recipes.search("sea charts", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id.to_string(), "recipe:tide");
        assert_eq!((hits[0].name.as_str(), hits[0].origin.as_deref()), ("Tide", Some("tide.example")));
        assert!(recipes.search("harbour", 10).unwrap().is_empty());

        let releases = recipes.releases("tide").unwrap();
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].version, "3.2.1");
        assert_eq!(releases[0].assets.len(), 4);
        assert_eq!(
            releases[0].assets[0].digest.as_deref(),
            Some("sha256:abcdefabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123")
        );
        assert!(recipes.releases("gone").is_err());
    }

    #[test]
    fn with_no_list_to_fetch_the_bundled_one_is_used_and_the_persons_own_recipe_wins() {
        // Nothing answers: the list that came with Crumpet Store stands in.
        let offline = Recipes::new(Arc::new(tide_web())).shared_at(Some(SHARED.into()));
        let bundled = crate::recipe::bundled();
        assert_eq!(offline.all().len(), bundled.len());

        // The person's own recipe replaces the shared one of the same id.
        let mut mine = bundled[0].clone();
        mine.name = "My mended one".into();
        let both = Recipes::new(Arc::new(tide_web())).shared_at(None).with_own(vec![mine.clone()]);
        let all = both.all();
        assert_eq!(all.len(), bundled.len());
        assert_eq!(all.iter().find(|one| one.id == mine.id).map(|one| one.name.as_str()), Some("My mended one"));
    }

    /// A website that cannot be reached is said to be so: the recipe is not blamed.
    /// One that answers with something the recipe cannot read is the recipe's to mend.
    #[test]
    fn an_unreachable_website_is_not_called_a_recipe_that_needs_mending() {
        struct Offline;
        impl Http for Offline {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::Network(format!("couldn't find {url}. Check your internet connection.")))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::Network(url.to_string()))
            }
        }
        let list: &'static str = Box::leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE} ] }}"#).into_boxed_str());
        let mut web = tide_web();
        web.pages.insert(SHARED, list);
        let recipes = Recipes::new(Arc::new(web)).shared_at(Some(SHARED.into()));
        let tide = recipes.all().into_iter().find(|one| one.id == "tide").unwrap();
        let offline = Recipes::new(Arc::new(Offline)).shared_at(None).with_own(vec![tide.clone()]);
        let said = offline.releases("tide").unwrap_err().to_string();
        assert!(said.contains("internet connection") && !said.contains("mending"), "{said}");
        // Reached, with a page that no longer says what the recipe looks for.
        let changed = Recipes::new(Arc::new(crate::recipe::tests::Web::default())).shared_at(None).with_own(vec![tide]);
        assert!(changed.releases("tide").unwrap_err().to_string().contains("needs mending"));
    }

    #[test]
    fn a_recipe_that_came_with_bilby_is_kept_when_the_published_list_lacks_it() {
        // The published list has one new recipe and a newer copy of a bundled one.
        let bundled = crate::recipe::bundled();
        let mut newer = bundled[0].clone();
        newer.name = "Published since".into();
        let newer = serde_json::to_string(&newer).unwrap();
        let list: &'static str =
            Box::leak(format!(r#"{{ "format": 1, "recipes": [ {TIDE}, {newer} ] }}"#).into_boxed_str());
        let mut web = tide_web();
        web.pages.insert(SHARED, list);
        let all = Recipes::new(Arc::new(web)).shared_at(Some(SHARED.into())).all();
        assert_eq!(all.len(), bundled.len() + 1);
        assert_eq!(
            all.iter().find(|one| one.id == bundled[0].id).map(|one| one.name.as_str()),
            Some("Published since")
        );
        assert!(bundled[1..].iter().all(|one| all.iter().any(|had| had.id == one.id)));
    }
}
