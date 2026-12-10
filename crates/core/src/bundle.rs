//! Lists of apps people bring to a device: the list Crumpet Store saves (to carry one's apps to
//! another device), or `winget export`'s file from a Windows computer, to move from
//! Windows in one step. Each app is taken as it is where it can be installed here, or
//! as the version this device has of the same app (Crumpet Store's list of well-known apps
//! names each by its ids at every store); one with neither is counted, not offered.

use crate::essentials;
use crate::model::{AppId, SourceKind};
use crate::platform::Platform;
use crate::state::Favourite;
use serde::Deserialize;

/// One app on a list, as the list names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub id: String,
    pub name: String,
}

/// The apps on a list: Crumpet Store's own (`state::Backup`), or winget's export. `None` for
/// anything else.
pub fn read(text: &str) -> Option<Vec<Wanted>> {
    if let Ok(backup) = serde_json::from_str::<crate::state::Backup>(text) {
        if backup.bilby_backup > 0 {
            let library = backup.library.into_iter().map(|app| Wanted { id: app.id, name: app.name });
            let favourites = backup.favourites.into_iter().map(|app| Wanted { id: app.id, name: app.name });
            return Some(library.chain(favourites).collect());
        }
    }
    // `winget export -o file.json`: {"Sources":[{"Packages":[{"PackageIdentifier":"Mozilla.Firefox"}]}]}
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Export {
        sources: Vec<Source>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Source {
        #[serde(default)]
        packages: Vec<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        #[serde(rename = "PackageIdentifier")]
        id: String,
    }
    let export: Export = serde_json::from_str(text).ok()?;
    let packages: Vec<Wanted> = export
        .sources
        .into_iter()
        .flat_map(|source| source.packages)
        .filter(|package| crate::model::valid_key(SourceKind::Winget, &package.id))
        // "Mozilla.Firefox": the name is what follows the publisher.
        .map(|package| Wanted {
            name: package.id.split_once('.').map_or(package.id.as_str(), |(_, name)| name).to_string(),
            id: format!("winget:{}", package.id),
        })
        .collect();
    Some(packages)
}

/// What came of a list on this device.
#[derive(Debug, Default)]
pub struct Here {
    /// Each app as it can be installed here.
    pub apps: Vec<Favourite>,
    /// The names of those with no version for this device.
    pub missing: Vec<String>,
}

/// The apps of a list as this device can have them: the same id where its store is in
/// use here, else this device's version of the same app (by Crumpet Store's list of well-known
/// apps), else missing. A name already taken (two ids of one app) is not repeated.
pub fn for_here(wanted: Vec<Wanted>, sources: &[SourceKind], platform: &Platform) -> Here {
    let mut here = Here::default();
    for app in wanted {
        let Some(id) = AppId::parse(&app.id).filter(|id| crate::model::valid_key(id.source, &id.key)) else {
            continue;
        };
        let known =
            essentials::all().iter().find(|known| known.ids.iter().any(|other| other.eq_ignore_ascii_case(&app.id)));
        let found = match known.and_then(|known| known.here(sources, platform).map(|summary| (known, summary))) {
            // Its well-known version here (on Linux, Firefox from Flathub for Windows' winget one).
            Some((known, summary)) => Some(Favourite {
                id: summary.id.to_string(),
                name: known.name.clone(),
                author: summary.author,
                summary: known.summary.clone(),
                brought: true,
            }),
            // Its own store is one this device uses.
            None if sources.contains(&id.source) => Some(Favourite {
                id: id.to_string(),
                name: app.name.clone(),
                author: String::new(),
                summary: String::new(),
                brought: true,
            }),
            None => None,
        };
        match found {
            Some(found) if !here.apps.iter().any(|seen| seen.id.eq_ignore_ascii_case(&found.id)) => {
                here.apps.push(found)
            }
            Some(_) => {}
            None => here.missing.push(app.name),
        }
    }
    here
}

#[cfg(test)]
mod tests;
