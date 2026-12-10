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
        crate::archive::UNSTATED => "Its uploader stated no rights for it: nobody has said it may be shared. It is held by the Internet Archive, not by Crumpet Store.".to_string(),
        licence => format!("Its uploader tagged it as free to share ({licence}). Nobody has checked that tag. It is held by the Internet Archive, not by Crumpet Store."),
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

/// The version a name carries: the first run of numbers joined by dots that has
/// at least one dot and is not an architecture's ("x86_64" has none).
fn version_in(name: &str) -> Option<String> {
    let found =
        regex::Regex::new(r"(?:^|[^0-9A-Za-z.])v?(\d+(?:\.\d+){1,3})").expect("a fixed pattern").captures(name)?;
    Some(found[1].to_string())
}

/// The files a downloaded torrent brought that the store can install: a package,
/// an AppImage, an installer. Archives, images and everything else are only shown
/// in their folder.
fn brought(torrent: &Torrent) -> Vec<Asset> {
    if torrent.place.is_empty() {
        return Vec::new();
    }
    let place = Path::new(&torrent.place);
    let mut assets = Vec::new();
    for (name, size) in torrent.files.iter().take(2000) {
        let file_name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let Some(info) = crate::asset::classify(file_name) else { continue };
        let installs = matches!(
            info.format,
            Format::AppImage
                | Format::Deb
                | Format::Rpm
                | Format::PacmanPkg
                | Format::Flatpak
                | Format::Apk
                | Format::Exe
                | Format::Msi
        );
        if !installs {
            continue;
        }
        // One file is the place itself; several lie under it.
        let path = if place.is_file() { place.to_path_buf() } else { place.join(name) };
        if !path.is_file() {
            continue;
        }
        assets.push(Asset {
            name: file_name.to_string(),
            size: *size,
            url: format!("{}{}", crate::torrent::DOWNLOADED, path.display()),
            digest: None,
            info: Some(info),
        });
        if assets.len() >= 12 {
            break;
        }
    }
    assets
}

/// A torrent started from another page (a project's, a recipe's) is all here:
/// keep it as a torrent of its own, and say which page offers to install what it
/// brought. `None` when it brought nothing the store installs, or the client did
/// not say which torrent it is.
pub fn offer_from(progress: &crate::torrent::Progress) -> Option<String> {
    let hash = progress.hash.to_ascii_lowercase();
    if !progress.finished || hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    crate::torrent::remember(Torrent {
        hash: hash.clone(),
        name: progress.name.clone(),
        files: progress.files.clone(),
        size: progress.files.iter().map(|(_, size)| size).sum(),
        ..Torrent::default()
    });
    crate::torrent::arrived(&hash, &progress.path, &progress.files);
    let torrent = crate::torrent::remembered(&hash)?;
    (!brought(&torrent).is_empty()).then(|| AppId::new(SourceKind::Torrent, hash).to_string())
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
            Error::NotFound("Crumpet Store has not been given that torrent. Paste its magnet link.".to_string())
        })?;
        let app = summary_of(&torrent);
        Ok(app)
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let torrent = crate::torrent::remembered(key).ok_or_else(|| {
            Error::NotFound("Crumpet Store has not been given that torrent. Paste its magnet link.".to_string())
        })?;
        // The torrent itself, to download. Once it has been, also each file it
        // brought that the store knows how to install, to be installed from where
        // it lies: offered, never done unasked.
        let mut assets = vec![Asset {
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
        }];
        assets.extend(brought(&torrent));
        Ok(vec![Release {
            // A torrent is one fixed thing. Where its name carries a version
            // ("tool-2.1.0-x86_64"), that is it; else the start of its hash stands
            // in for one, which the page does not show.
            version: version_in(&torrent.name).unwrap_or_else(|| torrent.hash[..8].to_string()),
            // When the site it was found on says it was put there.
            published: torrent.published.map(crate::model::date_from_unix).unwrap_or_default(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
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
