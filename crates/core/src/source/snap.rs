//! The Snap Store, through its public API.
//! <https://api.snapcraft.io/docs/>
//!
//! Snaps are installed by snapd, which needs administrator rights, so the store shows
//! the command rather than running it, as it does for distribution packages.

use super::{OnDevice, Source};
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const SNAP_API: &str = "https://api.snapcraft.io/v2/snaps";
const FIELDS: &str = "title,summary,description,publisher,version,media,download,license,confinement,categories";

pub struct SnapStore {
    http: Arc<dyn Http>,
    api: String,
    /// Where snapd keeps what it installed: one folder per snap, with `current`
    /// pointing at the revision in use. `/snap` on most systems, under `/var/lib`
    /// on those that keep `/` for the system (Arch, Fedora).
    roots: Vec<PathBuf>,
    /// Where snapd puts the app-menu entries of its snaps, as `snap_app.desktop`.
    entries: PathBuf,
    /// This device's processor as snapd names it ("amd64", "arm64"): only snaps built
    /// for it are found and offered. None asks for any.
    arch: Option<&'static str>,
}

impl SnapStore {
    pub fn new(http: Arc<dyn Http>) -> SnapStore {
        SnapStore::with_api(http, SNAP_API)
    }

    pub fn with_api(http: Arc<dyn Http>, api: &str) -> SnapStore {
        SnapStore {
            http,
            api: api.trim_end_matches('/').to_string(),
            roots: vec![PathBuf::from("/snap"), PathBuf::from("/var/lib/snapd/snap")],
            entries: PathBuf::from("/var/lib/snapd/desktop/applications"),
            arch: None,
        }
    }

    /// Only what is built for this processor: the Snap Store has a build of each snap
    /// for each processor it was made for, and snapd refuses one there is none for.
    pub fn for_arch(mut self, arch: Arch) -> SnapStore {
        self.arch = Some(match arch {
            Arch::X86_64 => "amd64",
            Arch::Aarch64 => "arm64",
            Arch::X86 => "i386",
            Arch::Arm32 => "armhf",
            Arch::Riscv64 => "riscv64",
        });
        self
    }

    /// The store's search, asked for this processor's builds only.
    fn find(&self, what: &str) -> String {
        let arch = self.arch.map(|arch| format!("&architecture={arch}")).unwrap_or_default();
        format!("{}/find?{what}&fields={FIELDS}{arch}", self.api)
    }

    /// The channel that would be installed here: this processor's stable one, else
    /// its first. None where the snap has no build for this processor.
    fn channel<'a>(&self, info: &'a Info) -> Option<&'a Channel> {
        let here: Vec<&Channel> = info
            .channels
            .iter()
            .filter(|c| self.arch.is_none_or(|arch| c.channel.architecture.as_deref() == Some(arch)))
            .collect();
        here.iter().find(|c| c.channel.risk.as_deref() == Some("stable")).or(here.first()).copied()
    }

    /// Look for installed snaps somewhere else (a test's folders).
    pub fn installed_under(mut self, root: &Path, entries: &Path) -> SnapStore {
        self.roots = vec![root.to_path_buf()];
        self.entries = entries.to_path_buf();
        self
    }

    /// The version of a snap that is on this device, from the description it
    /// carries. `None` when it is not installed.
    ///
    /// [Written from how snapd lays its folders out. Not run against a real snapd:
    /// the machine this was written on has none.]
    fn installed_version(&self, name: &str) -> Option<String> {
        let described = self
            .roots
            .iter()
            .find_map(|root| std::fs::read_to_string(root.join(name).join("current/meta/snap.yaml")).ok())?; // (not shown)
        let version = described.lines().find_map(|line| line.strip_prefix("version:"))?; // (not shown)
        let version = version.trim().trim_matches(['\'', '"']);
        Some(if version.is_empty() { "installed".to_string() } else { version.to_string() })
    }

    fn info(&self, key: &str) -> Result<Info> {
        if !crate::model::valid_key(SourceKind::Snap, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a snap name")));
        }
        Ok(serde_json::from_str(&self.http.get(&format!("{}/info/{key}?fields={FIELDS}", self.api))?)?)
    }
}

#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "super::each")]
    results: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    name: String,
    snap: Snap,
    revision: Option<Revision>,
}

#[derive(Deserialize)]
struct Revision {
    version: Option<String>,
}

#[derive(Deserialize)]
struct Snap {
    title: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    license: Option<String>,
    publisher: Option<Publisher>,
    #[serde(default)]
    media: Vec<Media>,
    /// What the Snap Store files it under: "photo-and-video".
    #[serde(default)]
    categories: Vec<Category>,
}

#[derive(Deserialize)]
struct Category {
    name: String,
}

#[derive(Deserialize)]
struct Publisher {
    #[serde(rename = "display-name")]
    display_name: Option<String>,
    /// "verified" or "starred" when the Snap Store has confirmed who they are.
    validation: Option<String>,
}

#[derive(Deserialize)]
struct Media {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

#[derive(Deserialize)]
struct Info {
    name: String,
    snap: Snap,
    #[serde(rename = "channel-map", default)]
    channels: Vec<Channel>,
}

#[derive(Deserialize)]
struct Channel {
    channel: ChannelName,
    /// "strict", or "classic" for a snap that is not held in at all.
    confinement: Option<String>,
    version: Option<String>,
    download: Option<Download>,
}

#[derive(Deserialize)]
struct ChannelName {
    architecture: Option<String>,
    risk: Option<String>,
    #[serde(rename = "released-at")]
    released_at: Option<String>,
}

#[derive(Deserialize)]
struct Download {
    size: Option<u64>,
}

fn summary_of(name: &str, snap: &Snap, version: Option<String>) -> AppSummary {
    let mut app =
        AppSummary::new(AppId::new(SourceKind::Snap, name), snap.title.clone().unwrap_or_else(|| name.to_string()));
    app.summary = snap.summary.clone().unwrap_or_default();
    app.license = snap.license.clone().filter(|l| !l.is_empty() && l != "unset");
    crate::categories::map::file(&mut app, snap.categories.iter().map(|c| crate::categories::map::snap(&c.name)));
    app.homepage = format!("https://snapcraft.io/{name}");
    app.version = version;
    if let Some(publisher) = &snap.publisher {
        app.author = publisher.display_name.clone().unwrap_or_default();
        app.verified = matches!(publisher.validation.as_deref(), Some("verified" | "starred"));
    }
    // Only pictures the Snap Store itself serves.
    app.icon_url = snap
        .media
        .iter()
        .find(|m| m.kind == "icon" && m.url.starts_with("https://dashboard.snapcraft.io/") && m.url.ends_with(".png"))
        .map(|m| m.url.clone());
    app
}

impl Source for SnapStore {
    fn kind(&self) -> SourceKind {
        SourceKind::Snap
    }

    /// The snaps on this device that a person installed: apps, also ones that run
    /// in a terminal, and not the runtimes and the snapd that came along with them.
    /// Each is there to be opened where it has a menu entry, and to be removed.
    fn installed_apps(&self) -> Vec<OnDevice> {
        let mut found: Vec<OnDevice> = Vec::new();
        for root in &self.roots {
            let mut snaps: Vec<PathBuf> =
                std::fs::read_dir(root).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
            snaps.sort();
            for folder in snaps {
                let snap = folder.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_string();
                let Ok(described) = std::fs::read_to_string(folder.join("current/meta/snap.yaml")) else { continue }; // (not shown)
                let said = |key: &str| {
                    described
                        .lines()
                        .find_map(|line| line.strip_prefix(key))
                        .map(|v| v.trim().trim_matches(['\'', '"']).to_string())
                };
                // A snap says what it is when it is not an app: "base", "snapd", "core".
                let kind = said("type:").unwrap_or_else(|| "app".to_string()); // (not shown)
                if kind != "app"
                    || !crate::model::valid_key(SourceKind::Snap, &snap)
                    || found.iter().any(|known| known.key == snap)
                {
                    continue;
                }
                // Its menu entries are `snap_app.desktop`; the one named after the
                // snap itself is the one it is known by.
                let entries = [format!("{snap}_{snap}.desktop")].into_iter().chain(
                    std::fs::read_dir(&self.entries)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .filter(|file| file.starts_with(&format!("{snap}_")) && file.ends_with(".desktop")), // (not shown)
                );
                let entry = entries.map(|file| self.entries.join(file)).find(|path| {
                    std::fs::read_to_string(path).is_ok_and(|text| super::system::menu_entry_name(&text).is_some())
                });
                let shown = entry
                    .as_ref()
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .and_then(|text| super::system::menu_entry_name(&text));
                let name = shown.or_else(|| said("title:")).unwrap_or_else(|| snap.clone()); // (not shown)
                found.push(OnDevice { key: snap, name, offered: true, entry });
            }
        }
        found
    }

    /// Wherever snapd is set up.
    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux && platform.linux.as_ref().is_some_and(|l| l.snap)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let url = self.find(&format!("q={}", url_encode(query.trim())));
        let found: Found = serde_json::from_str(&self.http.get(&url)?)?;
        Ok(found
            .results
            .into_iter()
            .filter(|hit| crate::model::valid_key(SourceKind::Snap, &hit.name))
            .take(limit)
            .map(|hit| {
                let mut app = summary_of(&hit.name, &hit.snap, hit.revision.and_then(|r| r.version));
                app.installed_version = self.installed_version(&hit.name);
                app
            })
            .collect())
    }

    /// The Snap Store's own categories that are this kind, in the store's order.
    /// [Run against api.snapcraft.io: `find?category=games` answered with 100.]
    fn lists_kind(&self, key: &str) -> bool {
        !crate::categories::map::names_under(&crate::categories::map::SNAP, crate::categories::map::snap, key, None)
            .is_empty()
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        let map = crate::categories::map::snap;
        let mut lists = Vec::new();
        for name in crate::categories::map::names_under(&crate::categories::map::SNAP, map, key, game) {
            let url = self.find(&format!("category={name}"));
            let found = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Found>(&text).ok());
            lists.push(found.map(|found| found.results).unwrap_or_default().into_iter());
        }
        let apps: Vec<AppSummary> = super::in_turn(lists)
            .filter(|hit| crate::model::valid_key(SourceKind::Snap, &hit.name))
            .map(|hit| {
                let mut app = summary_of(&hit.name, &hit.snap, hit.revision.and_then(|r| r.version));
                app.installed_version = self.installed_version(&hit.name);
                app
            })
            .take(limit)
            .collect();
        (!apps.is_empty()).then(|| super::Browsed { order: "As the Snap Store lists them".to_string(), apps })
    }

    fn tags(&self, key: &str) -> Vec<String> {
        let filed = self.info(key).map(|info| info.snap.categories).unwrap_or_default();
        // "featured" is the store's shop window, not a kind of app.
        filed.into_iter().map(|category| category.name).filter(|name| name != "featured").collect()
    }

    /// What the Snap Store files under the same category, in its own order.
    /// [Run against api.snapcraft.io: `find?category=photo-and-video` answered.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let plain = |name: &String| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let Some(category) = self.tags(key).into_iter().find(plain) else { return Vec::new() };
        let url = self.find(&format!("category={category}"));
        let found = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Found>(&text).ok());
        found
            .map(|found| found.results)
            .unwrap_or_default()
            .into_iter()
            .filter(|hit| hit.name != key && crate::model::valid_key(SourceKind::Snap, &hit.name))
            .take(limit)
            .map(|hit| summary_of(&hit.name, &hit.snap, hit.revision.and_then(|r| r.version)))
            .collect()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let info = self.info(key)?;
        let mut app = summary_of(&info.name, &info.snap, self.channel(&info).and_then(|c| c.version.clone()));
        app.installed_version = self.installed_version(&info.name);
        Ok(app)
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::SnapStore.label())
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.info(key)?.snap.description.filter(|d| !d.trim().is_empty()))
    }

    /// The app's screenshots, which the Snap Store serves beside its icon: only
    /// from the store's own host, and only still pictures.
    /// [The store's answer was read for one real snap, whose banner pictures come
    /// as screenshots too. Not seen in the app: this machine has no snapd, so a
    /// snap's page does not open here.]
    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok(info) = self.info(key) else { return Vec::new() };
        info.snap
            .media
            .iter()
            .filter(|m| m.kind == "screenshot" && m.url.starts_with("https://dashboard.snapcraft.io/")) // (not shown)
            .filter(|m| {
                let small = m.url.to_lowercase();
                // A "banner" is a strip or a logo for the store's own page, not a picture of the app.
                let banner = small.rsplit('/').next().is_some_and(|name| name.starts_with("banner"));
                (small.ends_with(".png") || small.ends_with(".jpg") || small.ends_with(".jpeg")) && !banner
            })
            .map(|m| m.url.clone())
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }

    fn safety(&self, key: &str) -> Vec<crate::safety::Fact> {
        let Ok(info) = self.info(key) else { return Vec::new() };
        // The channel that would be installed here: its confinement can differ from
        // another processor's.
        crate::safety::of_snap(self.channel(&info).and_then(|c| c.confinement.as_deref()).unwrap_or_default())
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let info = self.info(key)?;
        // This processor's stable channel; a snap with none is offered from its first.
        // One with no build for this processor offers nothing here.
        let Some(channel) = self.channel(&info) else {
            return Ok(Vec::new());
        };
        Ok(vec![Release {
            version: channel.version.clone().unwrap_or_else(|| "latest".to_string()),
            published: channel.channel.released_at.clone().unwrap_or_default().chars().take(10).collect(),
            prerelease: channel.channel.risk.as_deref().is_some_and(|risk| risk != "stable"),
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: info.name.clone(),
                size: channel.download.as_ref().and_then(|d| d.size).unwrap_or(0),
                url: format!("https://snapcraft.io/{}", info.name),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::SnapStore,
                    os: TargetOs::Known(Os::Linux),
                    // snapd picks the build for this machine.
                    arch: TargetArch::Unknown,
                    libc: None,
                    tv: false,
                    debug: false,
                }),
            }],
        }])
    }
}
