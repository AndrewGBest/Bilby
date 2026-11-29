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
use crate::platform::{Os, Platform};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const SNAP_API: &str = "https://api.snapcraft.io/v2/snaps";
const FIELDS: &str = "title,summary,description,publisher,version,media,download,license,confinement";

pub struct SnapStore {
    http: Arc<dyn Http>,
    api: String,
    /// Where snapd keeps what it installed: one folder per snap, with `current`
    /// pointing at the revision in use. `/snap` on most systems, under `/var/lib`
    /// on those that keep `/` for the system (Arch, Fedora).
    roots: Vec<PathBuf>,
    /// Where snapd puts the app-menu entries of its snaps, as `snap_app.desktop`.
    entries: PathBuf,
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
        }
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
    #[serde(default)]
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

    /// The snaps on this device that have an entry in the app menu: apps a person
    /// opens, not the runtimes and the snapd that came along with them.
    fn installed_apps(&self) -> Vec<OnDevice> {
        let mut found: Vec<OnDevice> = Vec::new();
        let mut entries: Vec<PathBuf> =
            std::fs::read_dir(&self.entries).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        entries.sort();
        for entry in entries {
            let file = entry.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_string();
            let Some((snap, app)) = file.strip_suffix(".desktop").and_then(|stem| stem.split_once('_')) else {
                continue;
            }; // (not shown)
            if !crate::model::valid_key(SourceKind::Snap, snap) || self.installed_version(snap).is_none() {
                continue;
            }
            let Some(name) =
                std::fs::read_to_string(&entry).ok().and_then(|text| super::system::menu_entry_name(&text))
            else {
                continue;
            };
            let device = OnDevice { key: snap.to_string(), name, offered: true, entry: Some(entry.clone()) };
            match found.iter_mut().find(|known| known.key == snap) {
                // A snap with several entries is known by the one named after it.
                Some(known) if app == snap => *known = device,
                Some(_) => {}
                None => found.push(device),
            }
        }
        found
    }

    /// Wherever snapd is set up.
    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux && platform.linux.as_ref().is_some_and(|l| l.snap)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let url = format!("{}/find?q={}&fields={FIELDS}", self.api, url_encode(query.trim()));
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

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let info = self.info(key)?;
        let stable = info.channels.iter().find(|c| c.channel.risk.as_deref() == Some("stable"));
        let mut app = summary_of(&info.name, &info.snap, stable.and_then(|c| c.version.clone()));
        app.installed_version = self.installed_version(&info.name);
        Ok(app)
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::SnapStore.label())
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.info(key)?.snap.description.filter(|d| !d.trim().is_empty()))
    }

    fn safety(&self, key: &str) -> Vec<crate::safety::Fact> {
        let Ok(info) = self.info(key) else { return Vec::new() };
        // The channel that would be installed: the stable one, else the first.
        let channel =
            info.channels.iter().find(|c| c.channel.risk.as_deref() == Some("stable")).or(info.channels.first());
        crate::safety::of_snap(channel.and_then(|c| c.confinement.as_deref()).unwrap_or_default())
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let info = self.info(key)?;
        // The stable channel; a snap with none is offered from its first channel.
        let Some(channel) = info
            .channels
            .iter()
            .find(|c| c.channel.risk.as_deref() == Some("stable"))
            .or_else(|| info.channels.first())
        else {
            return Ok(Vec::new());
        };
        let _ = &channel.channel.architecture;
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
