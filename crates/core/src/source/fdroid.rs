//! F-Droid, the catalog of free Android apps.
//!
//! * Search: `GET https://search.f-droid.org/api/search_apps?q=...`
//! * Versions: `GET https://f-droid.org/api/v1/packages/{id}`
//! * The file itself: `https://f-droid.org/repo/{id}_{versionCode}.apk`
//!
//! F-Droid builds and signs every app itself, so each version is one APK.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use serde::Deserialize;
use std::sync::Arc;

pub const FDROID_SEARCH: &str = "https://search.f-droid.org/api";
pub const FDROID_SITE: &str = "https://f-droid.org";
/// How many past versions are offered.
const VERSIONS: usize = 3;

pub struct FDroid {
    http: Arc<dyn Http>,
    search: String,
    site: String,
}

impl FDroid {
    pub fn new(http: Arc<dyn Http>) -> FDroid {
        FDroid::with_api(http, FDROID_SEARCH, FDROID_SITE)
    }

    pub fn with_api(http: Arc<dyn Http>, search: &str, site: &str) -> FDroid {
        FDroid { http, search: search.trim_end_matches('/').to_string(), site: site.trim_end_matches('/').to_string() }
    }

    fn find(&self, query: &str) -> Result<Vec<AppSummary>> {
        let url = format!("{}/search_apps?q={}", self.search, url_encode(query.trim()));
        let found: Found = serde_json::from_str(&self.http.get(&url)?)?;
        Ok(found
            .apps
            .into_iter()
            .filter_map(|hit| {
                // The app's id is the end of its page address.
                let id = hit.url.trim_end_matches('/').rsplit('/').next()?.to_string();
                if !crate::model::valid_key(SourceKind::FDroid, &id) {
                    return None;
                }
                let mut app = AppSummary::new(AppId::new(SourceKind::FDroid, id.clone()), hit.name);
                app.summary = hit.summary.unwrap_or_default();
                app.homepage = format!("https://f-droid.org/packages/{id}");
                app.icon_url = hit.icon.filter(|u| u.starts_with("https://") && u.ends_with(".png"));
                Some(app)
            })
            .collect())
    }
}

#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "super::each")]
    apps: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    name: String,
    summary: Option<String>,
    icon: Option<String>,
    url: String,
}

#[derive(Deserialize)]
struct Package {
    #[serde(rename = "suggestedVersionCode")]
    suggested: Option<u64>,
    #[serde(default)]
    packages: Vec<Version>,
}

#[derive(Deserialize)]
struct Version {
    #[serde(rename = "versionName")]
    name: String,
    #[serde(rename = "versionCode")]
    code: u64,
}

fn check(key: &str) -> Result<()> {
    if crate::model::valid_key(SourceKind::FDroid, key) {
        Ok(())
    } else {
        Err(Error::NotFound(format!("\"{key}\" is not an Android package name")))
    }
}

/// Where F-Droid's website lists a category: its name in lower case, with every run
/// of anything but letters and digits as one dash ("Cloud Storage & File Sync" is
/// `cloud-storage-file-sync`).
fn category_page(name: &str) -> String {
    let mut slug = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_string()
}

/// The apps on a page of F-Droid's website that lists a category, in its order.
fn listed_on(html: &str) -> Vec<AppSummary> {
    let between = |text: &str, from: &str| -> Option<String> {
        let rest = text.split(from).nth(1)?;
        let inner = rest.split_once('>').map(|(_, inner)| inner).unwrap_or(rest);
        Some(super::flathub::strip_html(inner.split("</").next()?).trim().to_string())
    };
    let mut apps: Vec<AppSummary> = Vec::new();
    for entry in html.split("class=\"package-header\" href=\"/en/packages/").skip(1) {
        let entry = entry.split("</a>").next().unwrap_or(entry);
        let Some(key) = entry.split('/').next().filter(|key| check(key).is_ok()) else { continue };
        if apps.iter().any(|seen| seen.id.key == key) {
            continue;
        }
        let Some(name) = between(entry, "class=\"package-name\"").filter(|name| !name.is_empty()) else { continue };
        let mut app = AppSummary::new(AppId::new(SourceKind::FDroid, key), name);
        app.summary = between(entry, "class=\"package-summary\"").unwrap_or_default();
        app.homepage = format!("https://f-droid.org/packages/{key}");
        app.icon_url = entry
            .split("class=\"package-icon\" src=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .filter(|url| url.starts_with("https://f-droid.org/repo/") && !url.contains(['?', ' ']))
            .map(str::to_string);
        apps.push(app);
    }
    apps
}

impl Source for FDroid {
    fn kind(&self) -> SourceKind {
        SourceKind::FDroid
    }

    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Android
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        Ok(self.find(query)?.into_iter().take(limit).collect())
    }

    /// F-Droid's own categories of this kind, from the pages of its website that list
    /// them (its search and its package service say nothing of categories, and its
    /// whole index is 76 MB). [Run against f-droid.org/en/categories/multimedia/.]
    fn lists_kind(&self, key: &str) -> bool {
        !crate::categories::map::names_under(
            &crate::categories::map::fdroid_names(),
            crate::categories::map::fdroid,
            key,
            None,
        )
        .is_empty()
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        let names = crate::categories::map::fdroid_names();
        let mut lists = Vec::new();
        for name in crate::categories::map::names_under(&names, crate::categories::map::fdroid, key, game) {
            let url = format!("{}/en/categories/{}/", self.site, category_page(name));
            let mut listed = self.http.get(&url).map(|html| listed_on(&html)).unwrap_or_default();
            for app in &mut listed {
                crate::categories::map::file(app, [crate::categories::map::fdroid(name)]);
            }
            lists.push(listed.into_iter());
        }
        let mut apps: Vec<AppSummary> = Vec::new();
        for app in super::in_turn(lists) {
            if !apps.iter().any(|seen| seen.id == app.id) {
                apps.push(app);
            }
        }
        apps.truncate(limit);
        (!apps.is_empty()).then(|| super::Browsed { order: "As F-Droid's website lists them".to_string(), apps })
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        check(key)?;
        // There is no "one app" address that answers with its name; searching for the
        // id finds it. If it does not, the id itself has to do.
        let found = self.find(key).unwrap_or_default().into_iter().find(|app| app.id.key == key);
        Ok(found.unwrap_or_else(|| {
            let mut app = AppSummary::new(AppId::new(SourceKind::FDroid, key), key.rsplit('.').next().unwrap_or(key));
            app.homepage = format!("https://f-droid.org/packages/{key}");
            app
        }))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        check(key)?;
        let package: Package = serde_json::from_str(&self.http.get(&format!("{}/api/v1/packages/{key}", self.site))?)?;
        let mut versions = package.packages;
        versions.dedup_by_key(|v| v.code);
        // The version F-Droid suggests first, then newer to older.
        versions.sort_by_key(|v| (Some(v.code) != package.suggested, std::cmp::Reverse(v.code)));
        Ok(versions
            .into_iter()
            .take(VERSIONS)
            .map(|v| Release {
                version: v.name,
                published: String::new(),
                prerelease: package.suggested.is_some_and(|suggested| v.code > suggested),
                downloads: None,
                notes: String::new(),
                assets: vec![Asset {
                    name: format!("{key}_{}.apk", v.code),
                    size: 0,
                    url: format!("{}/repo/{key}_{}.apk", self.site, v.code),
                    digest: None,
                    info: Some(AssetInfo {
                        format: Format::Apk,
                        os: TargetOs::Known(Os::Android),
                        arch: TargetArch::Universal,
                        libc: None,
                        tv: false,
                        debug: false,
                    }),
                }],
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_of_f_droids_website_that_lists_a_category_gives_each_app() {
        assert_eq!(category_page("Cloud Storage & File Sync"), "cloud-storage-file-sync");
        assert_eq!(category_page("Role-Playing Game"), "role-playing-game");
        let html = r#"<div id="package-list">
    <a class="package-header" href="/en/packages/org.videomator/">
	<img class="package-icon" src="https://f-droid.org/repo/org.videomator/en-US/icon_S80.png" width="40" />
	<div class="package-info"><h4 class="package-name">
			Videomator
		</h4><div class="package-desc"><span class="package-summary">Multi-track video &amp; audio editor</span></div></div>
</a>
    <a class="package-header" href="/en/packages/not a name/"><h4 class="package-name">Bad</h4></a>"#;
        let apps = listed_on(html);
        assert_eq!(apps.len(), 1);
        assert_eq!((apps[0].id.key.as_str(), apps[0].name.as_str()), ("org.videomator", "Videomator"));
        assert_eq!(apps[0].summary, "Multi-track video & audio editor");
        assert_eq!(apps[0].icon_url.as_deref(), Some("https://f-droid.org/repo/org.videomator/en-US/icon_S80.png"));
    }
}
