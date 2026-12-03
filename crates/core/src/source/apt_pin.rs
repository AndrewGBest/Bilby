//! Which version `apt install` would choose, when several of the system's lists have
//! the package: not simply the newest, but the one of highest priority (apt's
//! "candidate"), newest among those.
//!
//! A list's priority is 500, unless its archive says otherwise in its Release file:
//! `NotAutomatic: yes` (Debian's backports, a distribution's experimental archive) is 1,
//! and with `ButAutomaticUpgrades: yes` as well, 100. The person's own
//! `/etc/apt/preferences` and `preferences.d/` can set any of them ("Pin-Priority").
//! From `apt_preferences(5)`. [Read against Debian's and Ubuntu's own Release files of
//! 2026-12-03 (bookworm and its backports, which now call themselves
//! "oldstable-backports"; noble and noble-backports); not run on a machine with
//! backports configured.]

use std::path::Path;

/// What a list's archive says of itself, from its Release file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Archive {
    /// The host it comes from ("deb.debian.org"), for `Pin: origin`.
    pub host: String,
    pub suite: String,
    pub codename: String,
    pub origin: String,
    pub label: String,
    pub component: String,
    pub not_automatic: bool,
    pub but_automatic_upgrades: bool,
}

impl Archive {
    /// apt's priority for it when nothing is pinned.
    fn default_priority(&self) -> i32 {
        match (self.not_automatic, self.but_automatic_upgrades) {
            (true, true) => 100,
            (true, false) => 1,
            _ => 500,
        }
    }
}

/// The archive of a list, by the list's file name
/// (`deb.debian.org_debian_dists_bookworm-backports_main_binary-amd64_Packages`):
/// its Release file is beside it (`..._dists_bookworm-backports_InRelease`).
pub fn archive_of(lists_dir: &Path, list_name: &str) -> Archive {
    let parts: Vec<&str> = list_name.split('_').collect();
    let mut archive = Archive { host: parts.first().copied().unwrap_or("").to_string(), ..Archive::default() };
    let Some(at) = parts.iter().position(|part| *part == "dists") else { return archive };
    if let Some(component) = parts.get(at + 2).filter(|part| !part.starts_with("binary-")) {
        archive.component = component.to_string();
    }
    let stem = parts[..(at + 2).min(parts.len())].join("_");
    let text = ["InRelease", "Release"]
        .iter()
        .find_map(|name| std::fs::read_to_string(lists_dir.join(format!("{stem}_{name}"))).ok())
        .unwrap_or_default();
    for line in text.lines() {
        // The fields come first; the lists of files are indented, and the signature
        // ends the part that says anything.
        if line.starts_with("-----BEGIN PGP SIGNATURE") {
            break;
        }
        if line.starts_with(' ') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim();
        match key.trim() {
            "Suite" => archive.suite = value.to_string(),
            "Codename" => archive.codename = value.to_string(),
            "Origin" => archive.origin = value.to_string(),
            "Label" => archive.label = value.to_string(),
            "NotAutomatic" => archive.not_automatic = value.eq_ignore_ascii_case("yes"),
            "ButAutomaticUpgrades" => archive.but_automatic_upgrades = value.eq_ignore_ascii_case("yes"),
            _ => {}
        }
    }
    archive
}

/// One stanza of the person's preferences.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// Package names or `*`; a name may have `*` in it.
    packages: Vec<String>,
    rule: Rule,
    priority: i32,
}

#[derive(Debug, Clone, PartialEq)]
enum Rule {
    /// `Pin: release a=bookworm-backports, c=main`: each named field must match.
    Release(Vec<(String, String)>),
    /// `Pin: origin deb.example.org`: the host.
    Origin(String),
}

/// The pins of `/etc/apt/preferences` and the files of `preferences.d` (those with no
/// extension or `.pref`, as apt reads them), in the order apt reads them.
pub fn read_preferences(etc_apt: &Path) -> Vec<Pin> {
    let mut files = vec![etc_apt.join("preferences")];
    let mut more: Vec<_> = std::fs::read_dir(etc_apt.join("preferences.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            path.extension().is_none_or(|ext| ext == "pref")
                && name.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        })
        .collect();
    more.sort();
    files.extend(more);
    files.iter().filter_map(|file| std::fs::read_to_string(file).ok()).flat_map(|text| parse(&text)).collect()
}

/// The stanzas of one preferences file.
pub fn parse(text: &str) -> Vec<Pin> {
    let mut pins = Vec::new();
    for stanza in text.split("\n\n") {
        let (mut packages, mut rule, mut priority) = (Vec::new(), None, None);
        for line in stanza.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
            let Some((key, value)) = line.split_once(':') else { continue };
            let value = value.trim();
            match key.trim() {
                "Package" => packages = value.split_whitespace().map(str::to_string).collect(),
                "Pin" => {
                    rule = if let Some(release) = value.strip_prefix("release") {
                        let fields = release
                            .split(',')
                            .filter_map(|field| field.trim().split_once('='))
                            .map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches('"').to_string()))
                            .collect();
                        Some(Rule::Release(fields))
                    } else {
                        // A pin by version is about one version, not a list: not read.
                        value.strip_prefix("origin").map(|host| Rule::Origin(host.trim().trim_matches('"').to_string()))
                    }
                }
                "Pin-Priority" => priority = value.parse::<i32>().ok(),
                _ => {}
            }
        }
        if let (false, Some(rule), Some(priority)) = (packages.is_empty(), rule, priority) {
            pins.push(Pin { packages, rule, priority });
        }
    }
    pins
}

fn names(pin: &Pin, package: &str) -> bool {
    pin.packages.iter().any(|name| glob(name, package))
}

fn holds(rule: &Rule, archive: &Archive) -> bool {
    match rule {
        Rule::Origin(host) => *host == archive.host,
        Rule::Release(fields) => fields.iter().all(|(key, value)| {
            let have = match key.as_str() {
                "a" => &archive.suite,
                "n" => &archive.codename,
                "o" => &archive.origin,
                "l" => &archive.label,
                "c" => &archive.component,
                // A field this does not read (a version, an architecture): not matched,
                // so the pin is not taken for one it may not be.
                _ => return false,
            };
            glob(value, have)
        }),
    }
}

/// A pin's value against a field: as written, or with `*` standing for anything
/// (apt also reads `/regular expressions/`, which are not read here: no match).
fn glob(pattern: &str, text: &str) -> bool {
    if pattern.starts_with('/') {
        return false;
    }
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    let parts: Vec<&str> = parts.collect();
    if parts.is_empty() {
        return rest.is_empty();
    }
    for (n, part) in parts.iter().enumerate() {
        if n == parts.len() - 1 {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

/// apt's priority for a package from this archive: a pin naming the package wins over
/// one for every package (`*`), the first of each that matches; else the archive's own.
pub fn priority(pins: &[Pin], package: &str, archive: &Archive) -> i32 {
    let matching = |general: bool| {
        pins.iter()
            .filter(|pin| (pin.packages.iter().any(|name| name == "*")) == general)
            .find(|pin| (general || names(pin, package)) && holds(&pin.rule, archive))
            .map(|pin| pin.priority)
    };
    matching(false).or_else(|| matching(true)).unwrap_or_else(|| archive.default_priority())
}

#[cfg(test)]
mod tests;
