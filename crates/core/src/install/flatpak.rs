//! Running Flatpak, reading its progress, and knowing which apps it has installed.

use super::dirs::Dirs;
use super::launch::run_watched;
use crate::error::Result;
use std::path::PathBuf;

/// Run Flatpak and wait for it, giving up (and stopping it) when `keep_going` says so.
/// How far it has got is read from what it prints and passed on in thousandths.
pub fn run_flatpak(dirs: &Dirs, args: &[&str], keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
    run_watched(&dirs.flatpak, args, "Flatpak", Some(flatpak_progress), keep_going)
}

/// How far a Flatpak install has got, in thousandths, from a line it prints as it
/// goes: "Installing 2/5… ████  47%  30.9 MB/s" is the second of five things (the
/// app and what it needs), 47% fetched.
pub fn flatpak_progress(line: &str) -> Option<u64> {
    let rest = ["Installing ", "Updating "].iter().find_map(|start| line.trim_start().strip_prefix(start))?;
    let count: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '/').collect();
    let (at, of) = count.split_once('/')?;
    let (at, of): (u64, u64) = (at.parse().ok()?, of.parse().ok()?);
    if at == 0 || of == 0 || at > of {
        return None;
    }
    let percent = rest
        .split('%')
        .next()
        .filter(|_| rest.contains('%'))
        .map(|before| before.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>())
        .and_then(|digits| digits.into_iter().rev().collect::<String>().parse::<u64>().ok())
        .unwrap_or(0)
        .min(100);
    // Never quite full while it is still working: the last step is not fetching.
    Some((((at - 1) * 1000 + percent * 10) / of).min(990))
}

/// The versions of one add-on a listing of a remote holds, for one processor: the
/// last part of each `runtime/<id>/<arch>/<version>` line.
pub fn versions_listed(listing: &str, id: &str, arch: &str) -> Vec<String> {
    let start = format!("runtime/{id}/{arch}/");
    let mut found: Vec<String> = listing
        .lines()
        .filter_map(|line| line.trim().strip_prefix(&start))
        .filter(|version| {
            !version.is_empty() && version.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
        .map(str::to_string)
        .collect();
    found.dedup();
    found
}

/// The app an add-on says it is for, in its own description (`flatpak remote-info
/// --show-metadata`): the `ref=` under `[ExtensionOf]`.
pub fn extension_of(metadata: &str) -> Option<String> {
    let mut inside = false;
    for line in metadata.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[ExtensionOf]";
        } else if inside {
            if let Some(said) = line.strip_prefix("ref=") {
                let ok = said.starts_with("app/")
                    && said.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
                    && !said.contains("..");
                return ok.then(|| said.to_string());
            }
        }
    }
    None
}

/// The versions of an add-on an app takes, as the app's own description says: under
/// the `[Extension <point>]` whose point the add-on's name is or begins with,
/// `version=` (one) or `versions=` (several, with `;` between).
pub fn versions_wanted(metadata: &str, id: &str) -> Vec<String> {
    let mut inside = false;
    let mut wanted = Vec::new();
    for line in metadata.lines().map(str::trim) {
        if let Some(point) = line.strip_prefix("[Extension ").and_then(|rest| rest.strip_suffix(']')) {
            inside = id == point || id.strip_prefix(point).is_some_and(|rest| rest.starts_with('.'));
        } else if line.starts_with('[') {
            inside = false;
        } else if inside {
            if let Some(said) = line.strip_prefix("versions=").or_else(|| line.strip_prefix("version=")) {
                wanted.extend(said.split(';').map(str::trim).filter(|v| !v.is_empty()).map(str::to_string));
            }
        }
    }
    wanted
}

/// Which of an add-on's versions to install: the one its app takes, when there is
/// one; else the newest (the app may be behind what Flathub says of it, and an add-on
/// nothing takes does no harm). "stable" counts as newest; else by the numbers in
/// the name, so that "25.08" is after "9.08".
pub fn version_to_install(wanted: &[String], there: &[String]) -> Option<String> {
    if let Some(taken) = wanted.iter().find(|version| there.contains(version)) {
        return Some(taken.clone());
    }
    let numbers = |version: &str| -> Vec<u64> {
        version.split(|c: char| !c.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
    };
    there.iter().max_by_key(|version| (version.as_str() == "stable", numbers(version), (*version).clone())).cloned()
}

/// The full name of the version of an add-on to install, for an add-on Flathub has
/// in several: Flatpak will not choose between them unasked. Asked of Flatpak
/// itself: what the remote has of it, which app it is for, and which version that
/// app takes. `None` where any of that cannot be had, or it has no versions at all.
/// [Tried for real on 2026-12-05 with com.visualstudio.code.tool.fish, in six versions.]
pub fn add_on_to_install(dirs: &Dirs, id: &str) -> Option<String> {
    if !flatpak_app_id_ok(id) {
        return None;
    }
    let says = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new(&dirs.flatpak)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
    };
    let arch = says(&["--default-arch"])?.trim().to_string();
    let there = versions_listed(&says(&["remote-ls", "flathub", "--all", "--columns=ref"])?, id, &arch); // (not shown)
    let named = |version: &str| format!("runtime/{id}/{arch}/{version}");
    let newest = version_to_install(&[], &there)?;
    let wanted = says(&["remote-info", "--show-metadata", "flathub", &named(&newest)]) // (not shown)
        .and_then(|metadata| extension_of(&metadata))
        .and_then(|app| says(&["remote-info", "--show-metadata", "flathub", &app])) // (not shown)
        .map(|metadata| versions_wanted(&metadata, id))
        .unwrap_or_default();
    version_to_install(&wanted, &there).map(|version| named(&version))
}

/// Is this a name Flatpak would give an app: `org.example.App`, nothing that could be
/// taken for an option or a path?
pub fn flatpak_app_id_ok(id: &str) -> bool {
    id.len() <= 255
        && id.split('.').count() >= 2
        && id.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// The app Flatpak said it was installing: the id out of `app/<id>/<arch>/<branch>`.
pub(super) fn flatpak_app_named(said: &str) -> Option<String> {
    said.split_whitespace()
        .filter_map(|word| word.strip_prefix("app/"))
        .filter_map(|rest| rest.split('/').next())
        .find(|id| flatpak_app_id_ok(id))
        .map(str::to_string)
}

/// The Flatpak apps on the device, by id.
pub(super) fn flatpak_app_ids(roots: &[PathBuf]) -> Vec<String> {
    let mut ids = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root.join("app")) else { continue };
        ids.extend(entries.flatten().map(|e| e.file_name().to_string_lossy().to_string()));
    }
    ids
}

/// Is this Flatpak app on the device, in any of Flatpak's installations?
pub fn flatpak_app_installed(dirs: &Dirs, id: &str) -> bool {
    flatpak_app_id_ok(id) && dirs.flatpak_roots.iter().any(|root| root.join("app").join(id).is_dir())
}
