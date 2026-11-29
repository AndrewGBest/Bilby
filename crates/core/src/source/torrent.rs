//! Torrents the person brought to the store (see `crate::torrent`).
//!
//! This source lists nothing of its own: it knows the torrents whose links were
//! pasted or whose files were opened, and gives each a page. Where the person has
//! added search plugins (see `crate::torrent_search`), a search also asks those,
//! and what they find is shown the same way. Downloading is a torrent client's work.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{human_size, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use crate::torrent::Torrent;
use std::path::Path;

/// A torrent as a card and a page show it.
fn summary_of(torrent: &Torrent) -> AppSummary {
    let mut app = AppSummary::new(AppId::new(SourceKind::Torrent, torrent.hash.clone()), torrent.name.clone());
    app.summary = match (torrent.files.len(), torrent.size) {
        (0, 0) => "A torrent. Its files are known once a client has fetched its description.".to_string(),
        (0, size) => format!("A torrent, {} in all.", human_size(size)),
        (1, size) => format!("A torrent of one file, {}.", human_size(size)),
        (files, size) => format!("A torrent of {files} files, {} in all.", human_size(size)),
    };
    // Found by a search: the site it was found on, and how many people have all of it.
    app.author = torrent.site.clone();
    app.popularity = torrent.seeds;
    // The Archive's: what is and is not known of its rights is said first.
    let note = rights_note(torrent);
    if !note.is_empty() {
        app.warning = Some(note);
    }
    app.homepage = torrent.page.clone();
    app
}

pub struct Torrents;

/// Ask one of the person's search plugins, and keep what it finds so that each
/// result has a page. The ones most people have come first.
pub fn search_with(folder: &Path, helpers: &Path, plugin: &str, query: &str, limit: usize) -> Vec<AppSummary> {
    if query.trim().chars().count() < 3 {
        return Vec::new();
    }
    let (site, found) = crate::torrent_search::search(folder, helpers, plugin, query).unwrap_or_default();
    found_as_apps(&found, &site, limit)
}

/// What a search for torrents found, as apps to list: the ones most people have
/// first, each kept so that it has a page. `site` is where they were found.
pub fn found_as_apps(found: &[crate::torrent_search::Found], site: &str, limit: usize) -> Vec<AppSummary> {
    let mut found: Vec<Torrent> = found.iter().filter_map(|one| crate::torrent_search::torrent_of(one, site)).collect();
    found.sort_by_key(|torrent| std::cmp::Reverse(torrent.seeds.unwrap_or(0)));
    found.dedup_by(|a, b| a.hash == b.hash);
    found.truncate(limit.max(1));
    found
        .into_iter()
        .map(|torrent| {
            let mut app = summary_of(&torrent);
            app.install_label = Some(Format::Torrent.label().to_string());
            crate::torrent::remember(torrent);
            app
        })
        .collect()
}

/// What the Internet Archive has, each marked with what its uploader says of its
/// rights (see `archive`).
pub fn archive_as_apps(found: &[(crate::torrent_search::Found, String)], limit: usize) -> Vec<AppSummary> {
    let mut apps = Vec::new();
    for (one, rights) in found.iter().take(limit.max(1)) {
        let Some(mut torrent) = crate::torrent_search::torrent_of(one, crate::archive::SITE) else { continue };
        torrent.rights = rights.clone();
        let mut app = summary_of(&torrent);
        app.install_label = Some(Format::Torrent.label().to_string());
        crate::torrent::remember(torrent);
        apps.push(app);
    }
    apps
}

/// What is said of a torrent's rights, on its page: empty for one that is not from
/// the Internet Archive.
pub fn rights_note(torrent: &Torrent) -> String {
    match torrent.rights.as_str() {
        "" => String::new(),
        crate::archive::UNSTATED => "Its uploader stated no rights for it: nobody has said it may be shared. It is held by the Internet Archive, not by Bilby.".to_string(),
        licence => format!("Its uploader tagged it as free to share ({licence}). Nobody has checked that tag. It is held by the Internet Archive, not by Bilby."),
    }
}

/// The same for what was found on several sites at once (by the person's
/// qBittorrent, which asks all its plugins together).
pub fn found_by_site_as_apps(found: &[(String, crate::torrent_search::Found)], limit: usize) -> Vec<AppSummary> {
    let mut sites: Vec<&str> = found.iter().map(|(site, _)| site.as_str()).collect();
    sites.sort_unstable();
    sites.dedup();
    let mut apps = Vec::new();
    for site in sites {
        let here: Vec<_> = found.iter().filter(|(at, _)| at == site).map(|(_, one)| one.clone()).collect();
        apps.extend(found_as_apps(&here, site, limit));
    }
    apps
}

impl Source for Torrents {
    fn kind(&self) -> SourceKind {
        SourceKind::Torrent
    }

    /// On a computer, where there are torrent clients to hand over to.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Linux | Os::Windows | Os::MacOs)
    }

    /// Nothing here: the store knows of no place that lists torrents. The person's
    /// own search plugins are asked apart from this (see `search_with`), each by
    /// itself, so that a slow one holds nothing else up.
    fn search(&self, _query: &str, _limit: usize) -> Result<Vec<AppSummary>> {
        Ok(Vec::new())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let torrent = crate::torrent::remembered(key).ok_or_else(|| {
            Error::NotFound("Bilby has not been given that torrent. Paste its magnet link.".to_string())
        })?;
        let app = summary_of(&torrent);
        Ok(app)
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let torrent = crate::torrent::remembered(key).ok_or_else(|| {
            Error::NotFound("Bilby has not been given that torrent. Paste its magnet link.".to_string())
        })?;
        Ok(vec![Release {
            // A torrent is one fixed thing: its hash is the only version it has.
            version: torrent.hash[..8].to_string(),
            // When the site it was found on says it was put there.
            published: torrent.published.map(crate::model::date_from_unix).unwrap_or_default(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: torrent.name.clone(),
                size: torrent.size,
                url: torrent.magnet(),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::Torrent,
                    // What is inside decides where it runs, and that is not known yet.
                    os: TargetOs::Unknown,
                    arch: TargetArch::Any,
                    libc: None,
                    tv: false,
                    debug: false,
                }),
            }],
        }])
    }

    /// What is in it, as far as the torrent's file said.
    fn about(&self, key: &str) -> Result<Option<String>> {
        let Some(torrent) = crate::torrent::remembered(key) else { return Ok(None) };
        if torrent.files.is_empty() {
            return Ok(None);
        }
        let mut lines: Vec<String> =
            torrent.files.iter().take(200).map(|(path, size)| format!("{path}  ({})", human_size(*size))).collect();
        if torrent.files.len() > lines.len() {
            lines.push("…".to_string());
        }
        Ok(Some(lines.join("\n")))
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::Torrent.label())
    }
}
