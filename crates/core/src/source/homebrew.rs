//! Homebrew casks: Mac apps, through Homebrew's public JSON.
//! <https://formulae.brew.sh/docs/api/>
//!
//! A cask says where the app's own publisher serves its download and what its SHA-256
//! is. So the store does not need Homebrew installed: it fetches that file itself,
//! checks it against the checksum and hands it to macOS, exactly as for a file from a
//! release page.
//!
//! There is no search service. The list of casks with how often each was installed in
//! the last thirty days is one file of about a megabyte; names are matched against it,
//! and the details of the few best matches are then fetched one by one.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Arch, Os, Platform};
use serde::Deserialize;
use std::sync::Arc;

pub const BREW_API: &str = "https://formulae.brew.sh/api";
/// How many casks' details one search fetches.
const DETAILS_PER_SEARCH: usize = 5;

pub struct Homebrew {
    http: Arc<dyn Http>,
    api: String,
    arch: Arch,
    /// The Mac's macOS (major, minor), where known: which download is for it, and
    /// whether an app's requirement is met.
    macos: Option<(u32, u32)>,
}

impl Homebrew {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Homebrew {
        Homebrew::with_api(http, BREW_API, platform)
    }

    pub fn with_api(http: Arc<dyn Http>, api: &str, platform: &Platform) -> Homebrew {
        Homebrew { http, api: api.trim_end_matches('/').to_string(), arch: platform.arch, macos: platform.macos }
    }

    fn cask(&self, key: &str) -> Result<Cask> {
        if !crate::model::valid_key(SourceKind::Homebrew, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a cask name")));
        }
        Ok(serde_json::from_str(&self.http.get(&format!("{}/cask/{key}.json", self.api))?)?)
    }

    /// Cask names with their installs in the last thirty days, most installed first.
    fn installs(&self) -> Result<Vec<(String, u64)>> {
        let list: Analytics =
            serde_json::from_str(&self.http.get(&format!("{}/analytics/cask-install/30d.json", self.api))?)?;
        Ok(list
            .items
            .into_iter()
            .map(|i| (i.cask, i.count.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)))
            .collect())
    }
}

#[derive(Deserialize)]
struct Analytics {
    #[serde(default, deserialize_with = "super::each")]
    items: Vec<Installs>,
}

#[derive(Deserialize)]
struct Installs {
    cask: String,
    /// With thousands separators: "80,981".
    #[serde(default)]
    count: String,
}

#[derive(Deserialize)]
struct Cask {
    token: String,
    #[serde(default)]
    name: Vec<String>,
    desc: Option<String>,
    homepage: Option<String>,
    url: Option<String>,
    version: Option<String>,
    sha256: Option<String>,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    disabled: bool,
    /// Other downloads by macOS version and processor, e.g. `sequoia`, `arm64_sonoma`.
    #[serde(default)]
    variations: serde_json::Map<String, serde_json::Value>,
    /// What it needs: a processor (`arch`: `[{"type": "arm", "bits": 64}]`) and a
    /// macOS (`macos`: `{">=": ["14"]}`).
    #[serde(default)]
    depends_on: serde_json::Value,
}

/// The name Homebrew gives a macOS ("sonoma"), as its variations are keyed.
fn codename(major: u32) -> Option<&'static str> {
    Some(match major {
        11 => "big_sur",
        12 => "monterey",
        13 => "ventura",
        14 => "sonoma",
        15 => "sequoia",
        26 => "tahoe",
        _ => return None,
    })
}

/// A macOS as a cask names it: a number ("14", 14, "10.15") or a name ("sonoma").
fn macos_named(value: &serde_json::Value) -> Option<(u32, u32)> {
    if let Some(n) = value.as_u64() {
        return Some((n as u32, 0));
    }
    let text = value.as_str()?.trim_start_matches(':');
    if let Some(version) = crate::platform::macos_version(text) {
        return Some(version);
    }
    (11..=26).find(|major| codename(*major) == Some(text)).map(|major| (major, 0))
}

/// The download a cask has for one Mac: where, its checksum, and its version.
struct Download {
    url: String,
    sha256: Option<String>,
    version: Option<String>,
}

impl Cask {
    fn summary(&self) -> AppSummary {
        let name = self.name.first().cloned().unwrap_or_else(|| self.token.clone());
        let mut app = AppSummary::new(AppId::new(SourceKind::Homebrew, self.token.clone()), name);
        app.summary = self.desc.clone().unwrap_or_default();
        app.homepage = self
            .homepage
            .clone()
            .filter(|u| u.starts_with("https://"))
            .unwrap_or_else(|| format!("https://formulae.brew.sh/cask/{}", self.token));
        app.version = self.version.clone();
        // A cask names no author; the site it comes from says whose app it is.
        app.author = app
            .homepage
            .trim_start_matches("https://")
            .trim_start_matches("www.")
            .split('/')
            .next()
            .unwrap_or("")
            .to_string();
        if self.disabled || self.deprecated {
            app.warning = Some("Homebrew marks this app as no longer maintained.".to_string());
        }
        app
    }

    /// Can it run on this Mac at all? A processor or a macOS it says it needs, which
    /// this one is not or has not; what it does not say is taken as no obstacle.
    fn runs_on(&self, arch: Arch, macos: Option<(u32, u32)>) -> bool {
        let needs = &self.depends_on;
        let processor = needs.get("arch").and_then(|a| a.as_array()).is_none_or(|kinds| {
            kinds.iter().any(|kind| match kind.get("type").and_then(|t| t.as_str()) {
                Some("arm") => arch == Arch::Aarch64,
                Some("intel") => arch == Arch::X86_64,
                _ => true,
            })
        });
        let least = needs.get("macos").and_then(|m| m.get(">=")).and_then(|v| v.as_array()?.first().cloned());
        let system = match (least.as_ref().and_then(macos_named), macos) {
            (Some(least), Some(here)) => here >= least,
            _ => true,
        };
        processor && system
    }

    /// The download for this Mac: the variation named for its macOS (with `arm64_` in
    /// front on Apple silicon) where the cask has one, else the main entry. A variation
    /// carries its own version and checksum; one without a checksum is not checked,
    /// rather than checked against the main entry's, which belongs to another file.
    /// Homebrew-on-Linux's own (`x86_64_linux`) are never taken.
    fn download(&self, arch: Arch, macos: Option<(u32, u32)>) -> Option<Download> {
        let main =
            || Download { url: self.url.clone()?, sha256: self.sha256.clone(), version: self.version.clone() }.into();
        let wanted = macos.and_then(|(major, _)| codename(major)).map(|name| match arch {
            Arch::Aarch64 => format!("arm64_{name}"),
            _ => name.to_string(),
        });
        let Some(variation) = wanted.and_then(|name| self.variations.get(&name)) else { return main() };
        let Some(url) = variation.get("url").and_then(|u| u.as_str()) else { return main() };
        Some(Download {
            url: url.to_string(),
            sha256: variation.get("sha256").and_then(|s| s.as_str()).map(str::to_string),
            version: variation
                .get("version")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .or_else(|| self.version.clone()),
        })
    }
}

/// What kind of file an address ends in, as far as macOS is concerned.
fn format_of(file: &str) -> Option<Format> {
    let lower = file.to_lowercase();
    if lower.ends_with(".dmg") {
        Some(Format::Dmg)
    } else if lower.ends_with(".pkg") {
        Some(Format::MacPkg)
    } else if [".zip", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2"].iter().any(|ext| lower.ends_with(ext)) {
        Some(Format::Archive)
    } else {
        None
    }
}

impl Source for Homebrew {
    fn kind(&self) -> SourceKind {
        SourceKind::Homebrew
    }

    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::MacOs
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.iter().map(String::len).sum::<usize>() < 2 {
            return Ok(Vec::new());
        }
        // The list is already most-installed first, so the first matches are the best known.
        let matches: Vec<(String, u64)> = self
            .installs()?
            .into_iter()
            .filter(|(cask, _)| words.iter().all(|w| cask.contains(w.as_str())))
            .filter(|(cask, _)| crate::model::valid_key(SourceKind::Homebrew, cask))
            .take(limit.min(DETAILS_PER_SEARCH))
            .collect();
        Ok(matches
            .into_iter()
            .filter_map(|(token, count)| {
                // A cask whose details cannot be fetched is left out, not an error.
                let mut app = self.cask(&token).ok()?.summary();
                app.popularity = Some(count);
                Some(app)
            })
            .collect())
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        Ok(self.cask(key)?.summary())
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let cask = self.cask(key)?;
        // Nothing to offer a Mac it says it cannot run on.
        if !cask.runs_on(self.arch, self.macos) {
            return Ok(Vec::new());
        }
        let Some(Download { url, sha256, version }) =
            cask.download(self.arch, self.macos).filter(|d| d.url.starts_with("https://"))
        else {
            return Ok(Vec::new());
        };
        let file = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").replace("%20", " ");
        let Some(format) = format_of(&file) else { return Ok(Vec::new()) };
        // "no_check" means the publisher replaces the file in place, so there is nothing to check against.
        let digest = sha256.filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
        Ok(vec![Release {
            // The chosen download's own version: what is recorded as installed.
            version: version.unwrap_or_else(|| "latest".to_string()),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: file,
                size: 0,
                url,
                digest: digest.map(|hex| format!("sha256:{hex}")),
                info: Some(AssetInfo {
                    format,
                    os: TargetOs::Known(Os::MacOs),
                    // The cask already chose the download for this processor.
                    arch: TargetArch::One(self.arch),
                    libc: None,
                    tv: false,
                    debug: false,
                }),
            }],
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cask(json: &str) -> Cask {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_cask_says_what_mac_it_needs_and_is_offered_only_there() {
        // As Homebrew lists Whisky: Apple silicon only, macOS 14 or later.
        let whisky = cask(
            r#"{"token": "whisky", "url": "https://example.invalid/Whisky.zip", "version": "2.3.4",
                "depends_on": {"arch": [{"type": "arm", "bits": 64}], "macos": {">=": ["14"]}}}"#,
        );
        assert!(whisky.runs_on(Arch::Aarch64, Some((15, 0))));
        assert!(!whisky.runs_on(Arch::X86_64, Some((15, 0))), "not on an Intel Mac");
        assert!(!whisky.runs_on(Arch::Aarch64, Some((13, 6))), "not on macOS 13");
        assert!(whisky.runs_on(Arch::Aarch64, None), "a macOS not known is no obstacle");
    }

    #[test]
    fn the_download_for_this_macs_system_is_chosen_with_its_own_version() {
        // As Homebrew lists Logi Options+: the main entry is current and universal;
        // the variations are older builds for older systems.
        let logi = cask(
            r#"{"token": "logi-options+", "url": "https://example.invalid/current.zip", "version": "2.9",
                "sha256": "a", "variations": {
                  "big_sur": {"url": "https://example.invalid/old.zip", "version": "1.60", "sha256": "b"},
                  "monterey": {"url": "https://example.invalid/older.zip", "version": "1.93", "sha256": null},
                  "x86_64_linux": {"url": "https://example.invalid/linux.tar.xz"}}}"#,
        );
        let on = |arch, macos| logi.download(arch, macos).map(|d| (d.url, d.version, d.sha256)).unwrap();
        // An Intel Mac on Sonoma has no variation of its own: the current one.
        assert_eq!(on(Arch::X86_64, Some((14, 0))).1.as_deref(), Some("2.9"));
        // On Big Sur, its own, recorded as the version it is.
        assert_eq!(
            on(Arch::X86_64, Some((11, 7))),
            ("https://example.invalid/old.zip".into(), Some("1.60".into()), Some("b".into()))
        );
        // A variation with no checksum is not checked against the main entry's.
        assert_eq!(on(Arch::X86_64, Some((12, 0))).2, None);
        // Never Homebrew-on-Linux's, nor an Intel one on Apple silicon.
        assert_eq!(on(Arch::Aarch64, Some((11, 0))).0, "https://example.invalid/current.zip");
    }
}
