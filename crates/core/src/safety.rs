//! What each source does, and does not do, to keep the person safe.
//!
//! Every source answers the same five questions, in the same order, so that two of
//! them can be compared at a glance. Each answer is a fact about the place or the
//! file, never a verdict on one app: a careful project on GitHub can be safer than a
//! careless one anywhere.
//!
//! [The answers are Bilby's own wording of how each source works, written from what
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
    /// The question it answers. Empty for a fact about one app alone.
    pub about: &'static str,
    pub text: String,
}

pub const CHECKS: &str = "Who checks it";
pub const BUILDS: &str = "Who builds it";
pub const DOWNLOAD: &str = "Is the download checked";
pub const REACH: &str = "What it can touch";
pub const UPDATES: &str = "Who updates it";

fn fact(mark: Mark, about: &'static str, text: &str) -> Fact {
    Fact { mark, about, text: text.to_string() }
}

/// The five answers for a source.
pub fn of_source(kind: SourceKind) -> Vec<Fact> {
    use Mark::{Good, Note, Risk};
    use SourceKind as S;
    let checks = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "The packagers of your system"),
        S::Flathub => (Good, "Flathub, when an app is first submitted"),
        S::FDroid => (Good, "F-Droid's volunteers, who read the source"),
        S::Homebrew => (Good, "Homebrew's maintainers, change by change"),
        S::MacAppStore => (Good, "Apple, before every release"),
        S::MicrosoftStore => (Good, "Microsoft, before it is listed"),
        S::GooglePlay => (Good, "Google, before it is listed"),
        S::Steam => (Good, "Steam, before a game goes on sale"),
        S::Gog => (Good, "GOG, which chooses and tests each game"),
        S::Winget => (Note, "Automatic checks and moderators at Microsoft"),
        S::Snap => (Note, "Automatic checks. Few are read by a person"),
        S::Recipe => (Note, "People read the recipe. Nobody checks the app"),
        S::Web => (Note, "Nobody. It is a website like any other"),
        S::GitHub | S::GitLab | S::Codeberg => (Risk, "Nobody. Anyone can publish here"),
        S::Aur => (Risk, "Nobody. Other users may flag a bad one"),
        S::Own => (Risk, "Only whoever keeps the list"),
    };
    let builds = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "Your system's project, from source"),
        S::FDroid => (Good, "F-Droid, from source"),
        S::Flathub => (Note, "Flathub, sometimes around the developer's own program"),
        S::Aur => (Note, "This computer, from a volunteer's script"),
        S::Web => (Note, "Nothing is installed. The site runs in a browser"),
        S::Own => (Note, "Whoever the list's keeper says"),
        _ => (Note, "The developer"),
    };
    let download = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "Signed by your system's project"),
        S::Flathub => (Good, "Signed by Flathub"),
        S::Snap => (Good, "Signed by the Snap Store"),
        S::FDroid => (Good, "Signed by F-Droid"),
        S::Homebrew | S::Winget => (Good, "Against the checksum its listing keeps"),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay | S::Gog => (Good, "By the store it comes from"),
        S::GitHub | S::GitLab | S::Codeberg | S::Own | S::Recipe => {
            (Note, "Against a checksum, where one is published")
        }
        S::Aur => (Note, "Only as far as the script says"),
        S::Web => (Note, "Nothing is downloaded"),
    };
    let reach = match kind {
        S::Flathub => (Good, "Only what it asks for. It runs in a sandbox"),
        S::FDroid | S::GooglePlay => (Good, "Only what you allow, one permission at a time"),
        S::MacAppStore => (Good, "Only what macOS allows. It runs in a sandbox"),
        S::Web => (Good, "Only what a browser allows a website"),
        S::Snap => (Note, "Most run in a sandbox. Some ask for full access"),
        S::MicrosoftStore => (Note, "Some run in a sandbox. Others are ordinary programs"),
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Note, "Everything you can. Installing uses administrator rights"),
        S::Homebrew | S::Steam | S::Gog => (Note, "Everything you can. There is no sandbox"),
        S::Winget => (Note, "Everything you can. Many installers ask for administrator rights"),
        S::GitHub | S::GitLab | S::Codeberg | S::Own | S::Recipe => (Risk, "Everything you can. There is no sandbox"),
        S::Aur => (Risk, "The whole system, also while it installs"),
    };
    let updates = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "Your system, along with everything else"),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay => (Good, "The store it comes from"),
        S::Web => (Good, "Nobody needs to. A website is always current"),
        S::Gog => (Note, "You do, from GOG"),
        _ => (Good, "Bilby, when you say so"),
    };
    vec![
        fact(checks.0, CHECKS, checks.1),
        fact(builds.0, BUILDS, builds.1),
        fact(download.0, DOWNLOAD, download.1),
        fact(reach.0, REACH, reach.1),
        fact(updates.0, UPDATES, updates.1),
    ]
}

/// The answers for one app and the file that would be installed: its source's, made
/// more exact where more is known, followed by what the source says of this app alone.
pub fn of_app(app: &AppSummary, option: Option<&InstallOption>, own: Vec<Fact>) -> Vec<Fact> {
    let kind = app.id.source;
    let mut facts = of_source(kind);
    // A checksum beside this very file is better than "where one is published".
    let listed = matches!(kind, SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg | SourceKind::Own);
    if let Some(option) = option.filter(|option| listed && option.plan.action != Action::ShowCommand) {
        facts[2] = match install::checkable_digest(&option.asset) {
            Some(_) => fact(Mark::Good, DOWNLOAD, "Against the checksum published with it"),
            None => fact(Mark::Note, DOWNLOAD, "No checksum is published for this file"),
        };
        // A Flatpak is sandboxed wherever it was fetched from.
        if option.plan.action == Action::FlatpakBundle {
            facts[3] = fact(Mark::Good, REACH, "Only what it asks for. It runs in a sandbox");
        }
    }
    // What this one app asks to reach goes right under what its source allows.
    facts.splice(4..4, own);
    if app.verified {
        let said = format!("{} has confirmed that its developer publishes it", kind.label());
        facts.insert(1, Fact { mark: Mark::Good, about: "", text: said });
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
            "This app asks to read all your files"
        } else {
            "This app asks to read and change all your files"
        };
        facts.push(fact(Mark::Risk, "", text));
    }
    if devices.iter().any(|device| device == "all") {
        facts.push(fact(Mark::Note, "", "This app asks for every device, such as the camera"));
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
    fn every_source_answers_the_same_questions_in_the_same_order() {
        for kind in ALL {
            let asked: Vec<&str> = of_source(kind).iter().map(|fact| fact.about).collect();
            assert_eq!(asked, [CHECKS, BUILDS, DOWNLOAD, REACH, UPDATES], "{kind:?}");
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
        assert_eq!(asks(&["xdg-config/GIMP:create", "host"], &[]), ["This app asks to read and change all your files"]);
        assert_eq!(asks(&["home:ro"], &["dri"]), ["This app asks to read all your files"]);
        assert_eq!(asks(&["xdg-download"], &["all"]), ["This app asks for every device, such as the camera"]);
        assert!(asks(&["xdg-pictures:ro"], &["dri"]).is_empty());
    }
}
