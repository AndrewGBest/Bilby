//! What each source does, and does not do, to keep the person safe.
//!
//! Every source says the same five things, in the same order, so that two of
//! them can be compared at a glance. Each line is a fact about the place or the
//! file, never a verdict on one app: a careful project on GitHub can be safer than a
//! careless one anywhere.
//!
//! [The lines are Bilby's own wording of how each source works, written from what
//! the sources publish about themselves. Nobody at those sources has read them.]

use crate::install::{self, Action};
use crate::model::{AppSummary, InstallOption, SourceKind};

/// How a fact reads: a protection the person gets, something worth knowing, or a
/// risk they take on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Good,
    Note,
    Risk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub mark: Mark,
    pub text: String,
}

const SANDBOXED: &str = "Sandboxed. It can only access what it asks for.";
const LOOSE: &str = "Not sandboxed. It can access everything you can.";

fn fact(mark: Mark, text: &str) -> Fact {
    Fact { mark, text: text.to_string() }
}

/// Five things about a source, always in this order: who reviews what it carries,
/// who builds it, how the download is checked, what an app from it can reach, and
/// who updates it. Each is a whole sentence that reads by itself.
pub fn of_source(kind: SourceKind) -> Vec<Fact> {
    use Mark::{Good, Note, Risk};
    use SourceKind as S;
    // The place itself looks at nothing that is put on it: said of it by name.
    let unreviewed = format!("{} has no review process. Anyone can publish there.", kind.label());
    let checks = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "Your system's packagers review every package."),
        S::Flathub => (Good, "Flathub reviews each app when it is first submitted."),
        S::FDroid => (Good, "F-Droid's volunteers read the source code of every app."),
        S::Homebrew => (Good, "Homebrew's maintainers review every change."),
        S::MacAppStore => (Good, "Apple reviews every release."),
        S::MicrosoftStore => (Good, "Microsoft reviews apps before listing them."),
        S::GooglePlay => (Good, "Google reviews apps before listing them."),
        S::Steam => (Good, "Steam reviews games before they go on sale."),
        S::Gog => (Good, "GOG picks and tests every game it sells."),
        S::Winget => (Note, "Microsoft runs automatic checks, and moderators approve each listing."),
        S::Snap => (Note, "The Snap Store runs automatic checks. Few apps are reviewed by a person."),
        S::Recipe => (Note, "People review the recipe, but nobody reviews the app."),
        S::Web => (Note, "Nobody reviews it. It is a website like any other."),
        S::GitHub | S::GitLab | S::Codeberg => (Risk, unreviewed.as_str()),
        S::Aur => (Risk, "The AUR has no review process. Other users can report bad packages."),
        S::Own => (Risk, "Only the person who runs this list decides what is on it."),
    };
    let builds = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "Your system's project builds it from source code."),
        S::FDroid => (Good, "F-Droid builds it from source code."),
        S::Flathub => (Note, "Flathub builds it, sometimes by repackaging the developer's own build."),
        S::Aur => (Note, "Your computer builds it, using a script written by a volunteer."),
        S::Web => (Note, "Nothing is installed. The website runs in a browser."),
        S::Own => (Note, "The list's owner decides where the files come from."),
        _ => (Note, "The developer builds it."),
    };
    let download = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => {
            (Good, "Signed by your system's project and checked before it is installed.")
        }
        S::Flathub => (Good, "Signed by Flathub and checked before it is installed."),
        S::Snap => (Good, "Signed by the Snap Store and checked before it is installed."),
        S::FDroid => (Good, "Signed by F-Droid and checked before it is installed."),
        S::Homebrew | S::Winget => (Good, "Bilby checks that the download matches its listing."),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay | S::Gog => {
            (Good, "Downloaded and checked by the store itself.")
        }
        S::GitHub | S::GitLab | S::Codeberg | S::Own | S::Recipe => {
            (Note, "Bilby checks that the download is genuine when a checksum is published for it.")
        }
        S::Aur => (Note, "Downloads are checked only when the build script includes checksums."),
        S::Web => (Note, "Nothing is downloaded."),
    };
    let reach = match kind {
        S::Flathub => (Good, SANDBOXED),
        S::FDroid | S::GooglePlay => (Good, "Sandboxed. It can only access what you allow."),
        S::MacAppStore => (Good, "Sandboxed by macOS."),
        S::Web => (Good, "It can only do what a browser lets a website do."),
        S::Snap => (Note, "Usually sandboxed. Some apps ask for full access."),
        S::MicrosoftStore => (Note, "Some apps are sandboxed. Others are ordinary programs."),
        S::Pacman | S::Apt | S::Dnf | S::Zypper => {
            (Note, "Not sandboxed. It can access everything you can, and installing needs administrator rights.")
        }
        S::Homebrew | S::Steam | S::Gog => (Note, LOOSE),
        S::Winget => (Note, "Not sandboxed. Many installers ask for administrator rights."),
        S::GitHub | S::GitLab | S::Codeberg | S::Own | S::Recipe => (Risk, LOOSE),
        S::Aur => (Risk, "Not sandboxed. The build script can change the whole system while it installs."),
    };
    let updates = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "Updated together with the rest of your system."),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay => (Good, "Updated by the store it comes from."),
        S::Web => (Good, "Always current. A website needs no updates."),
        S::Gog => (Note, "You update it yourself, from GOG."),
        _ => (Good, "Bilby updates it, based on your settings."),
    };
    vec![
        fact(checks.0, checks.1),
        fact(builds.0, builds.1),
        fact(download.0, download.1),
        fact(reach.0, reach.1),
        fact(updates.0, updates.1),
    ]
}

/// The answers for one app and the file that would be installed: its source's, made
/// more exact where more is known, with what the source says of this app alone.
pub fn of_app(app: &AppSummary, option: Option<&InstallOption>, own: Vec<Fact>) -> Vec<Fact> {
    let kind = app.id.source;
    let mut facts = of_source(kind);
    // Whether this very file has a checksum is better than "when one is published".
    let listed = matches!(kind, SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg | SourceKind::Own);
    if let Some(option) = option.filter(|option| listed && option.plan.action != Action::ShowCommand) {
        facts[2] = match install::checkable_digest(&option.asset) {
            Some(_) => fact(Mark::Good, "Bilby checks that the download is the genuine file."),
            None => fact(Mark::Note, "Bilby cannot check this download. No checksum is published for it."),
        };
        // A Flatpak is sandboxed wherever it was fetched from.
        if option.plan.action == Action::FlatpakBundle {
            facts[3] = fact(Mark::Good, SANDBOXED);
        }
    }
    // What this one app asks to reach goes right under what its source allows.
    facts.splice(4..4, own);
    if app.verified {
        let said = format!("{} has confirmed that the developer publishes this app.", kind.label());
        facts.insert(1, Fact { mark: Mark::Good, text: said });
    }
    facts
}

/// What a Flatpak may reach beyond its sandbox, from the permissions Flathub lists:
/// `filesystems` ("host", "home:ro", "xdg-download") and `devices` ("all", "dri").
pub fn of_flatpak(filesystems: &[String], devices: &[String]) -> Vec<Fact> {
    let mut facts = Vec::new();
    let wide = |entry: &&String| {
        let place = entry.split(':').next().unwrap_or("");
        matches!(place, "host" | "home" | "~") // (not shown)
    };
    let all: Vec<&String> = filesystems.iter().filter(wide).collect();
    if !all.is_empty() {
        let only_reads = all.iter().all(|entry| entry.ends_with(":ro")); // (not shown)
        let text = if only_reads {
            "This app asks to read all your files."
        } else {
            "This app asks to read and change all your files."
        };
        facts.push(fact(Mark::Risk, text));
    }
    if devices.iter().any(|device| device == "all") {
        facts.push(fact(Mark::Note, "This app asks to use every device, such as the camera."));
    }
    facts
}

/// What to say before the first install from a source where nobody checks what is
/// published and nothing holds the app in: a title and the explanation. `None` for
/// the sources that need no such word.
pub fn before_first_install(kind: SourceKind) -> Option<(String, String)> {
    let text = match kind {
        SourceKind::Aur => "The AUR is not a store. It holds build scripts that Arch users share with each other, and nobody reviews them before they appear. The script runs on this computer and installs with administrator rights. Install only what you trust.".to_string(),
        SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg => format!(
            "Nobody checks what projects publish on {}. The file comes straight from the project and runs without a sandbox, so it can do whatever you can. Install only what you trust.",
            kind.label()
        ),
        SourceKind::Own => "This app is on a list you added yourself. Nobody but the list's keeper vouches for it, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        SourceKind::Recipe => "Bilby fetches this app from its maker's website by following a shared recipe. Nobody checks the app itself, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        _ => return None,
    };
    Some((format!("Your first install from {}", kind.label()), text))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [SourceKind; 21] = [
        SourceKind::GitHub,
        SourceKind::Flathub,
        SourceKind::Codeberg,
        SourceKind::Aur,
        SourceKind::Pacman,
        SourceKind::Apt,
        SourceKind::Dnf,
        SourceKind::Zypper,
        SourceKind::Web,
        SourceKind::GitLab,
        SourceKind::Homebrew,
        SourceKind::Winget,
        SourceKind::Snap,
        SourceKind::FDroid,
        SourceKind::Steam,
        SourceKind::MacAppStore,
        SourceKind::MicrosoftStore,
        SourceKind::Gog,
        SourceKind::GooglePlay,
        SourceKind::Own,
        SourceKind::Recipe,
    ];

    #[test]
    fn every_source_says_five_things_in_whole_sentences() {
        for kind in ALL {
            let facts = of_source(kind);
            assert_eq!(facts.len(), 5, "{kind:?}");
            assert!(facts.iter().all(|fact| fact.text.ends_with('.')), "{kind:?}");
        }
    }

    #[test]
    fn a_word_comes_first_only_where_nobody_checks_and_nothing_holds_the_app_in() {
        for kind in ALL {
            let facts = of_source(kind);
            let unchecked = facts[0].mark == Mark::Risk || kind == SourceKind::Recipe;
            let loose = facts[3].mark == Mark::Risk;
            assert_eq!(before_first_install(kind).is_some(), unchecked && loose, "{kind:?}");
        }
        assert!(before_first_install(SourceKind::GitLab).unwrap().1.contains("on GitLab."));
    }

    #[test]
    fn a_flatpak_that_asks_for_all_files_says_so() {
        let asks = |files: &[&str], devices: &[&str]| -> Vec<String> {
            let files: Vec<String> = files.iter().map(|s| s.to_string()).collect();
            let devices: Vec<String> = devices.iter().map(|s| s.to_string()).collect();
            of_flatpak(&files, &devices).into_iter().map(|fact| fact.text).collect()
        };
        assert_eq!(
            asks(&["xdg-config/GIMP:create", "host"], &[]),
            ["This app asks to read and change all your files."]
        );
        assert_eq!(asks(&["home:ro"], &["dri"]), ["This app asks to read all your files."]);
        assert_eq!(asks(&["xdg-download"], &["all"]), ["This app asks to use every device, such as the camera."]);
        assert!(asks(&["xdg-pictures:ro"], &["dri"]).is_empty());
    }
}
