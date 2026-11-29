//! Torrents the person brought to the store (see `crate::torrent`).
//!
//! This source lists nothing by itself and is asked nothing over the network: it
//! only knows the torrents whose links were pasted or whose files were opened, and
//! gives each a page. Downloading is a torrent client's work.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::model::{human_size, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};

pub struct Torrents;

impl Source for Torrents {
    fn kind(&self) -> SourceKind {
        SourceKind::Torrent
    }

    /// On a computer, where there are torrent clients to hand over to.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Linux | Os::Windows | Os::MacOs)
    }

    /// Nothing to search: the store knows of no place that lists torrents.
    fn search(&self, _query: &str, _limit: usize) -> Result<Vec<AppSummary>> {
        Ok(Vec::new())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let torrent = crate::torrent::remembered(key).ok_or_else(|| {
            Error::NotFound("Bilby has not been given that torrent. Paste its magnet link.".to_string())
        })?;
        let mut app = AppSummary::new(AppId::new(SourceKind::Torrent, torrent.hash.clone()), torrent.name.clone());
        app.summary = match (torrent.files.len(), torrent.size) {
            (0, _) => "A torrent. Its files are known once a client has fetched its description.".to_string(),
            (1, size) => format!("A torrent of one file, {}.", human_size(size)),
            (files, size) => format!("A torrent of {files} files, {} in all.", human_size(size)),
        };
        Ok(app)
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let torrent = crate::torrent::remembered(key).ok_or_else(|| {
            Error::NotFound("Bilby has not been given that torrent. Paste its magnet link.".to_string())
        })?;
        Ok(vec![Release {
            // A torrent is one fixed thing: its hash is the only version it has.
            version: torrent.hash[..8].to_string(),
            published: String::new(),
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
