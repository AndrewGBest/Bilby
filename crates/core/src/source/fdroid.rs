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

/// The most a list of F-Droid's changes may weigh to be fetched for the home page.
const CHANGES_AT_MOST: u64 = 6_000_000;

impl FDroid {
    /// The apps F-Droid added lately, newest first. Its whole index is 76 MB; beside
    /// it are lists of what changed since a day, and the widest of those that is not
    /// too heavy (about ten days, five or six MB) names each new app in full.
    /// [Run against f-droid.org's entry.json and diff of 2026-11-23.]
    fn newly_added(&self, limit: usize) -> Vec<AppSummary> {
        #[derive(Deserialize)]
        struct Entry {
            diffs: std::collections::HashMap<String, Diff>,
        }
        #[derive(Deserialize)]
        struct Diff {
            name: String,
            #[serde(default)]
            size: u64,
        }
        // A list of changes says a field (or a language of one, or a whole app) was
        // taken away with `null`, so each app is read on its own, and an app that
        // cannot be read is left out without the others.
        #[derive(Deserialize)]
        struct Changes {
            #[serde(default)]
            packages: std::collections::HashMap<String, serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct Changed {
            metadata: Option<Metadata>,
        }
        type Said<T> = Option<std::collections::HashMap<String, Option<T>>>;
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Metadata {
            added: Option<u64>,
            name: Said<String>,
            summary: Said<String>,
            icon: Said<Icon>,
            categories: Option<Vec<String>>,
        }
        #[derive(Deserialize)]
        struct Icon {
            name: String,
        }
        let Ok(text) = self.http.get(&format!("{}/repo/entry.json", self.site)) else { return Vec::new() };
        let Ok(entry) = serde_json::from_str::<Entry>(&text) else { return Vec::new() };
        // Each list is of the changes since the time it is named after.
        let since = entry
            .diffs
            .iter()
            .filter(|(_, diff)| diff.size <= CHANGES_AT_MOST && diff.name.starts_with('/') && !diff.name.contains(".."))
            .filter_map(|(time, diff)| Some((time.parse::<u64>().ok()?, diff.name.clone())))
            .min();
        let Some((since, name)) = since else { return Vec::new() };
        let Ok(text) = self.http.get(&format!("{}/repo{name}", self.site)) else { return Vec::new() }; // (not shown)
        let Ok(changes) = serde_json::from_str::<Changes>(&text) else { return Vec::new() };
        // In English where there is a choice, as F-Droid's own pages are by default.
        fn english<T>(said: &Said<T>) -> Option<&T> {
            let said = said.as_ref()?;
            let given = |lang: &str| said.get(lang).and_then(Option::as_ref);
            given("en-US").or_else(|| {
                let mut langs: Vec<&String> =
                    said.iter().filter(|(_, text)| text.is_some()).map(|(lang, _)| lang).collect();
                langs.sort();
                given(langs.first()?)
            })
        }
        let mut found: Vec<(u64, AppSummary)> = changes
            .packages
            .into_iter()
            .filter_map(|(key, changed)| {
                let metadata = serde_json::from_value::<Changed>(changed).ok()?.metadata?;
                let added = metadata.added?;
                if added < since || check(&key).is_err() {
                    return None;
                }
                let mut app =
                    AppSummary::new(AppId::new(SourceKind::FDroid, key.clone()), english(&metadata.name)?.trim());
                app.summary = english(&metadata.summary).map(|s| s.trim().to_string()).unwrap_or_default();
                app.homepage = format!("https://f-droid.org/packages/{key}");
                app.icon_url = english(&metadata.icon)
                    .map(|icon| format!("https://f-droid.org/repo{}", icon.name))
                    .filter(|url| url.ends_with(".png") && !url.contains(['?', ' ', '#']) && !url.contains(".."));
                let names = crate::categories::map::fdroid_names();
                let filed: Vec<_> = metadata
                    .categories
                    .iter()
                    .flatten()
                    .filter_map(|said| names.iter().find(|name| name.eq_ignore_ascii_case(said)))
                    .map(|name| crate::categories::map::fdroid(name))
                    .collect();
                crate::categories::map::file(&mut app, filed);
                Some((added, app))
            })
            .filter(|(_, app)| !app.name.is_empty())
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        found.into_iter().take(limit).map(|(_, app)| app).collect()
    }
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

    /// What it added lately: five or six megabytes to learn, so only when the person
    /// has come to the end of the home page, not at every start.
    fn later_collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        let new = self.newly_added(limit);
        if new.is_empty() {
            return Vec::new();
        }
        vec![("New on F-Droid".to_string(), new)]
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
        // Which processors each build is for, from the app's page: an app may be built
        // once per processor under one version (VLC: four builds of 3.7.2), and the one
        // F-Droid suggests is only one of them. Without the page, each build is taken
        // to be for any processor, as before.
        let processors = self
            .http
            .get(&format!("{}/en/packages/{key}/", self.site))
            .map(|html| native_code(&html))
            .unwrap_or_default();
        // One release a version, with a file for each of its builds.
        let mut releases: Vec<Release> = Vec::new();
        for v in versions {
            let builds: Vec<TargetArch> = match processors.get(&v.code) {
                // Its own code for these processors only: a file for each.
                Some(abis) if !abis.is_empty() => abis.iter().map(|abi| arch_of_abi(abi)).collect(),
                _ => vec![TargetArch::Universal],
            };
            let assets = builds.into_iter().map(|arch| Asset {
                name: format!("{key}_{}.apk", v.code),
                size: 0,
                url: format!("{}/repo/{key}_{}.apk", self.site, v.code),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::Apk,
                    os: TargetOs::Known(Os::Android),
                    arch,
                    libc: None,
                    tv: false,
                    debug: false,
                }),
            });
            let count = releases.len();
            match releases.iter_mut().find(|release| release.version == v.name) {
                Some(release) => release.assets.extend(assets),
                None if count < VERSIONS => releases.push(Release {
                    version: v.name,
                    published: String::new(),
                    prerelease: package.suggested.is_some_and(|suggested| v.code > suggested),
                    downloads: None,
                    notes: String::new(),
                    assets: assets.collect(),
                }),
                None => {}
            }
        }
        Ok(releases)
    }
}

/// Each build's processors (version code → Android's names for them, "arm64-v8a"), as
/// the app's page on F-Droid's website lists them. A build with no code of its own for
/// any processor lists none. [Read from f-droid.org/en/packages/org.videolan.vlc/.]
fn native_code(html: &str) -> std::collections::HashMap<u64, Vec<String>> {
    let mut found = std::collections::HashMap::new();
    for version in html.split("<li class=\"package-version\"").skip(1) {
        let version = version.split("</li>").next().unwrap_or(version);
        // "<b>Version 3.7.2</b> (13070208)"
        let Some(code) = version
            .split("</b> (")
            .nth(1)
            .and_then(|rest| rest.split(')').next())
            .and_then(|code| code.trim().parse::<u64>().ok())
        else {
            continue;
        };
        let abis: Vec<String> = version
            .split("<code class=\"package-nativecode\">")
            .skip(1)
            .filter_map(|rest| rest.split('<').next())
            .map(|abi| abi.trim().to_string())
            .filter(|abi| !abi.is_empty())
            .collect();
        found.insert(code, abis);
    }
    found
}

/// Android's name for a processor, as Crumpet Store's.
fn arch_of_abi(abi: &str) -> TargetArch {
    use crate::platform::Arch;
    match abi {
        "arm64-v8a" => TargetArch::One(Arch::Aarch64),
        "armeabi-v7a" | "armeabi" => TargetArch::One(Arch::Arm32),
        "x86_64" => TargetArch::One(Arch::X86_64),
        "x86" => TargetArch::One(Arch::X86),
        _ => TargetArch::Foreign("a processor Android rarely runs on"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_f_droid_added_lately_come_from_its_widest_light_list_of_changes() {
        struct Repo;
        impl Http for Repo {
            fn get(&self, url: &str) -> Result<String> {
                match url {
                    "https://f-droid.org/repo/entry.json" => Ok(r#"{"timestamp":1796600000000,"index":{"name":"/index-v2.json","size":76324782},
                        "diffs":{"1793989171752":{"name":"/diff/1793989171752.json","size":14061781},
                                 "1795400000000":{"name":"/diff/1795400000000.json","size":5437000},
                                 "1796064801709":{"name":"/diff/1796064801709.json","size":1240779}}}"#
                        .to_string()),
                    "https://f-droid.org/repo/diff/1795400000000.json" => Ok(r#"{"repo":{},"packages":{
                        "app.justyo.android.floss":{"metadata":{"added":1796215983187,"name":{"en-US":"Yo - Just Yo"},
                            "summary":{"en-US":"The simplest app in the world."},"categories":["Messaging"],
                            "icon":{"en-US":{"name":"/app.justyo.android.floss/en-US/icon_VWu3B.png","sha256":"5","size":1}}},"versions":{}},
                        "org.older.app":{"metadata":{"added":1790000000000,"lastUpdated":1796000000000,"name":{"en-US":"Older"}}},
                        "org.updated.only":{"metadata":{"lastUpdated":1796000000000},"versions":{}},
                        "org.removed":null,
                        "org.summary.taken":{"metadata":{"added":1795600000000,"name":{"en-US":"Taken Away","fr":null},"summary":null}},
                        "org.name.gone":{"metadata":{"added":1795600000000,"name":{"en-US":null}}},
                        "de.only.german":{"metadata":{"added":1795500000000,"name":{"de":"Nur Deutsch"},
                            "icon":{"de":{"name":"/x/../../etc/icon.png"}}}}}}"#
                        .to_string()),
                    _ => Err(Error::NotFound(url.to_string())),
                }
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let fdroid = FDroid::new(Arc::new(Repo));
        assert!(fdroid.collections(10).is_empty(), "not fetched with the home page's first rows");
        let lists = fdroid.later_collections(10);
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].0, "New on F-Droid");
        let new = &lists[0].1;
        let names: Vec<&str> = new.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(
            names,
            ["Yo - Just Yo", "Taken Away", "Nur Deutsch"],
            "newest first; not what was only updated, or added before, or has no name"
        );
        assert_eq!(new[0].id.to_string(), "fdroid:app.justyo.android.floss");
        assert_eq!(new[0].summary, "The simplest app in the world.");
        assert_eq!(
            new[0].icon_url.as_deref(),
            Some("https://f-droid.org/repo/app.justyo.android.floss/en-US/icon_VWu3B.png")
        );
        assert!(new[0].categories.contains(&"chat"), "{:?}", new[0].categories);
        assert_eq!(new[2].icon_url, None, "a picture outside the repository is not taken");
        assert_eq!(new[1].summary, "");
    }

    #[test]
    fn each_builds_processors_are_read_from_the_apps_page() {
        let html = r#"<ul class="package-versions-list">
			<li class="package-version" id="latest"><a name="suggested"></a>
				<div class="package-version-header"><a name="3.7.2"></a><a name="13070208"></a>
					<b>Version 3.7.2</b> (13070208) <span class="suggested-badge">suggested</span></div>
				<p class="package-version-nativecode"><code class="package-nativecode">x86_64</code></p>
			</li>
			<li class="package-version"><div class="package-version-header"><b>Version 3.7.2</b> (13070206)</div>
				<p class="package-version-nativecode"><code class="package-nativecode">arm64-v8a</code>
				<code class="package-nativecode">armeabi-v7a</code></p></li>
			<li class="package-version"><div class="package-version-header"><b>Version 1.0</b> (100)</div></li>
		</ul>"#;
        let found = native_code(html);
        assert_eq!(found[&13070208], ["x86_64"]);
        assert_eq!(found[&13070206], ["arm64-v8a", "armeabi-v7a"]);
        assert!(found[&100].is_empty(), "no code of its own: for any processor");
        assert_eq!(arch_of_abi("arm64-v8a"), TargetArch::One(crate::platform::Arch::Aarch64));
    }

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
