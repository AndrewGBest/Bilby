//! What each source does, and does not do, to keep the person safe.
//!
//! Every source says the same five things, in the same order, so that two of
//! them can be compared at a glance. Each line is a fact about the place or the
//! file, never a verdict on one app: a careful project on GitHub can be safer than a
//! careless one anywhere.
//!
//! [The lines are Crumpet Store's own wording of how each source works, written from what
//! the sources publish about themselves. Nobody at those sources has read them.]

use crate::asset::Format;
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

/// What a fact is about. The five that every source has come in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    Review,
    Build,
    Download,
    Access,
    Updates,
    /// Who publishes this one app, where the source has confirmed it.
    Publisher,
    Other,
}

const IN_ORDER: [About; 5] = [About::Review, About::Build, About::Download, About::Access, About::Updates];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub mark: Mark,
    pub about: About,
    pub text: String,
    /// What a sandboxed app asks to reach beyond its sandbox, under the fact that
    /// says it is sandboxed: each with what it is about ("Files") and what it asks.
    pub permissions: Vec<Permission>,
}

/// One thing an app asks leave for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    pub mark: Mark,
    /// What it is about: "Files", "Network", "Devices".
    pub about: &'static str,
    pub text: String,
}

const LOOSE: &str = "Not sandboxed. It can access your files and anything else you can.";

fn fact(mark: Mark, text: &str) -> Fact {
    Fact { mark, about: About::Other, text: text.to_string(), permissions: Vec::new() }
}

/// Five things about a source, always in this order: who reviews what it carries,
/// who builds it, how the download is checked, what an app from it can reach, and
/// who updates it. Each is a whole sentence that reads by itself.
///
/// `system` is the name of the system this is ("Arch Linux"), whose own packagers
/// are the ones spoken of for its repositories.
pub fn of_source(kind: SourceKind, system: &str) -> Vec<Fact> {
    use Mark::{Good, Note, Risk};
    use SourceKind as S;
    // The place itself looks at nothing that is put on it: said of it by name.
    let name = kind.label();
    let unreviewed = format!("{name} has no review process. Anyone can publish there.");
    let packagers = format!("{system}'s packagers review every package.");
    let from_source = format!("{system} builds it from source code.");
    let unbuilt = format!("{name} does not build it. The file comes straight from the developer.");
    let signer = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => system,
        _ => name,
    };
    let signed = format!("Signed by {signer} and checked before it is installed.");
    let by_store = format!("The download is verified by {name}.");
    let store_updates = format!("{name} updates it.");
    let checks = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, packagers.as_str()),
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
        S::Recipe => (Note, "Crumpet Store's maintainers review the recipe, but nobody reviews the app."),
        S::Web => (Note, "Nobody reviews it. It is a website like any other."),
        S::GitHub | S::GitLab | S::Codeberg => (Risk, unreviewed.as_str()),
        S::Aur => (Risk, "The AUR has no review process. Other users can report bad packages."),
        S::Own => (Risk, "This list has no review process. Whoever runs it decides what is on it."),
        S::Torrent => (Risk, "Nobody reviews a torrent. Anyone can make one and name it anything."),
    };
    let builds = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, from_source.as_str()),
        S::FDroid => (Good, "F-Droid builds it from source code."),
        S::Flathub => (Note, "Flathub builds it, sometimes by repackaging the developer's own build."),
        S::Aur => (Note, "Your computer builds it, using a script written by a volunteer."),
        S::Web => (Note, "Nothing is installed. The website runs in a browser."),
        S::Own => (Note, "The list's owner decides where the files come from."),
        S::Torrent => (Risk, "Whoever made the torrent put the files in it. That may not be the developer."),
        S::GitHub | S::GitLab | S::Codeberg => (Note, unbuilt.as_str()),
        _ => (Note, "The developer builds it."),
    };
    let download = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper | S::Flathub | S::Snap | S::FDroid => (Good, signed.as_str()),
        S::Homebrew | S::Winget => (Good, "Crumpet Store checks that the download matches its listing."),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay | S::Gog => (Good, by_store.as_str()),
        S::GitHub | S::GitLab | S::Codeberg | S::Own | S::Recipe => {
            (Note, "Crumpet Store verifies the download when the developer publishes a checksum.")
        }
        S::Aur => (Note, "Downloads are checked only when the build script includes checksums."),
        S::Torrent => (
            Note,
            "Every piece is checked against the torrent. That does not prove the files are what their names say.",
        ),
        S::Web => (Note, "Nothing is downloaded."),
    };
    let reach = match kind {
        S::Flathub => (Good, "Sandboxed. Each app is limited to its own permissions, shown on its page."),
        S::FDroid | S::GooglePlay => (Good, "Sandboxed. It can only access what you allow."),
        S::MacAppStore => (Good, "Sandboxed by macOS."),
        S::Web => (Good, "It can only do what a browser lets a website do."),
        S::Snap => (Note, "Usually sandboxed. Some apps ask for full access."),
        S::MicrosoftStore => (Note, "Some apps are sandboxed. Others are ordinary programs."),
        S::Pacman | S::Apt | S::Dnf | S::Zypper => {
            (
            Note,
            "Not sandboxed. It can access your files and anything else you can, and installing needs administrator rights.",
        )
        }
        S::Homebrew | S::Steam | S::Gog => (Note, LOOSE),
        S::Winget => (Note, "Not sandboxed. Many installers ask for administrator rights."),
        S::GitHub | S::GitLab | S::Codeberg | S::Own | S::Recipe | S::Torrent => (Risk, LOOSE),
        S::Aur => (Risk, "Not sandboxed. The build script can change the whole system while it installs."),
    };
    let updates = match kind {
        S::Pacman | S::Apt | S::Dnf | S::Zypper => (Good, "Updated together with the rest of your system."),
        S::Steam | S::MacAppStore | S::MicrosoftStore | S::GooglePlay => (Good, store_updates.as_str()),
        S::Web => (Good, "Always current. A website needs no updates."),
        S::Gog => (Note, "You update it yourself, from GOG."),
        S::Torrent => (Note, "Crumpet Store cannot update it. A newer version is another torrent."),
        // snapd refreshes what it installed, several times a day, and asks nobody.
        S::Snap => (Good, "Updates by itself in the background. You do not need to do anything."),
        _ => (Good, "Crumpet Store updates it, based on your settings."),
    };
    let five = [checks, builds, download, reach, updates];
    five.into_iter().zip(IN_ORDER).map(|((mark, text), about)| Fact { about, ..fact(mark, text) }).collect()
}

/// The answers for one app and the file that would be installed: its source's, made
/// more exact where more is known, with what the source says of this app alone.
pub fn of_app(app: &AppSummary, option: Option<&InstallOption>, own: Vec<Fact>, system: &str) -> Vec<Fact> {
    let kind = app.id.source;
    let mut facts = of_source(kind, system);
    // Whether this very file has a checksum is better than "when one is published".
    let listed = matches!(kind, SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg | SourceKind::Own);
    if let Some(option) = option.filter(|option| listed && option.plan.action != Action::ShowCommand) {
        facts[2] = match install::checkable_digest(&option.asset) {
            Some(_) => fact(Mark::Good, "Crumpet Store checks that the download is the genuine file."),
            None => fact(Mark::Note, "Crumpet Store cannot check this download. No checksum is published for it."),
        };
        // A Flatpak is sandboxed wherever it was fetched from.
        if option.plan.action == Action::FlatpakBundle {
            facts[3] = fact(Mark::Good, "Sandboxed by Flatpak.");
        }
    }
    // What kind of file it is changes what installing it does, whatever the source.
    if let Some(option) = option.filter(|_| {
        !matches!(
            kind,
            SourceKind::Pacman
                | SourceKind::Apt
                | SourceKind::Dnf
                | SourceKind::Zypper
                | SourceKind::Aur
                | SourceKind::Snap
        )
    }) {
        let format = option.info.format;
        if matches!(format, Format::Deb | Format::Rpm | Format::PacmanPkg | Format::Snap) {
            facts[3] = fact(
                Mark::Risk,
                "Not sandboxed. Installing it needs administrator rights, and it can change the whole system.",
            );
        } else if matches!(format, Format::Apk | Format::ApkBundle) {
            facts[3] = fact(Mark::Good, "Sandboxed by Android. It can only access what you allow.");
        }
        // Only fetched, never installed: the next version is fetched the same way.
        if option.plan.action == Action::Reveal {
            facts[4] = fact(Mark::Note, "Crumpet Store downloads new versions. You unpack and run them yourself.");
        }
    }
    // A torrent its maker offers (an image, a large download): the torrent comes
    // from the maker, so its check of every piece is a real one. Nothing in it is
    // installed, opened or kept up to date by the store.
    if let Some(option) = option.filter(|option| kind != SourceKind::Torrent && option.info.format == Format::Torrent) {
        let from = app.origin.clone().filter(|origin| !origin.is_empty()).unwrap_or_else(|| kind.label().to_string());
        facts[2] = fact(
            Mark::Good,
            &format!("The torrent comes from {from}, and every piece is checked against it as it arrives."),
        );
        facts[3] = fact(Mark::Note, "Crumpet Store only downloads it. Nothing in it is opened or installed.");
        facts[4] = fact(Mark::Note, "Crumpet Store cannot update it. A newer version is another download.");
        let _ = option;
    }
    // A snap says for itself whether it is confined, and a Flatpak what it asks to
    // reach: that takes the place of what is said of the source in general.
    let mut own = own;
    if matches!(kind, SourceKind::Snap | SourceKind::Flathub) && !own.is_empty() {
        facts[3] = own.remove(0);
    } else if kind == SourceKind::Flathub {
        // On the app's own page, "shown on its page" would send the person in a circle.
        facts[3] = fact(Mark::Good, "Sandboxed by Flatpak.");
    }
    // Whatever was put in their places, the five are still about the same five things.
    for (fact, about) in facts.iter_mut().zip(IN_ORDER) {
        fact.about = about;
    }
    // Anything else the source says of this one app goes right under that.
    facts.splice(4..4, own);
    if app.verified {
        let said = format!("{} has confirmed that the developer publishes this app.", kind.label());
        facts.insert(1, Fact { about: About::Publisher, ..fact(Mark::Good, &said) });
    }
    facts
}

/// What a Flatpak may reach beyond its sandbox, from the permissions Flathub lists:
/// `filesystems` ("host", "home:ro", "xdg-download"), `devices` ("all", "dri") and
/// `shared` ("network", "ipc"). One fact, that it is sandboxed, with what it asks
/// for under it: always its files and the network, so that "its permissions" is
/// never left for the person to look up.
pub fn of_flatpak(filesystems: &[String], devices: &[String], shared: &[String]) -> Vec<Fact> {
    let place = |entry: &String| entry.split(':').next().unwrap_or("").to_string();
    let everything = |entry: &&String| matches!(place(entry).as_str(), "host" | "home" | "~"); // (not shown)
                                                                                               // The person's own folders. The rest ("xdg-config/app", "/tmp") is the app's own.
    let folder = |entry: &&String| {
        let place = place(entry);
        ["xdg-download", "xdg-documents", "xdg-pictures", "xdg-music", "xdg-videos", "xdg-desktop"] // (not shown)
            .iter()
            .any(|known| place == *known || place.starts_with(&format!("{known}/")))
            || place.starts_with("~/") // (not shown)
    };
    let asks = |mark: Mark, about: &'static str, text: &str| Permission { mark, about, text: text.to_string() };
    let all: Vec<&String> = filesystems.iter().filter(everything).collect();
    let mut permissions = Vec::new();
    permissions.push(if !all.is_empty() {
        match all.iter().all(|entry| entry.ends_with(":ro")) {
            // (not shown)
            true => asks(Mark::Risk, FILES, "It can read all your files."),
            false => asks(Mark::Risk, FILES, "It can read and change all your files."),
        }
    } else if filesystems.iter().any(|entry| folder(&entry)) {
        asks(Mark::Note, FILES, "It can reach some of your folders, such as Downloads or Pictures.")
    } else {
        asks(Mark::Good, FILES, "It can only open the files you choose.")
    });
    permissions.push(match shared.iter().any(|what| what == "network") {
        true => asks(Mark::Note, NETWORK, "It can use the network."),
        false => asks(Mark::Good, NETWORK, "It cannot use the network."),
    });
    if devices.iter().any(|device| device == "all") {
        permissions.push(asks(Mark::Note, DEVICES, "It can use every device, such as the camera."));
    }
    // Sandboxed all the same, but a sandbox with all the person's files in it holds little.
    let mark = if permissions.iter().any(|p| p.mark == Mark::Risk) { Mark::Note } else { Mark::Good };
    vec![Fact { permissions, ..fact(mark, "Sandboxed. It can reach only what it has permission for.") }]
}

pub const FILES: &str = "Files";
pub const NETWORK: &str = "Network";
pub const DEVICES: &str = "Devices";

/// Whether a snap is held in, from the `confinement` the Snap Store lists for it:
/// "strict", or "classic" and "devmode", which are not held in at all.
pub fn of_snap(confinement: &str) -> Vec<Fact> {
    let held_in = match confinement {
        "strict" => true,
        "classic" | "devmode" => false,
        _ => return Vec::new(),
    };
    vec![if held_in {
        fact(Mark::Good, "Sandboxed. This snap is confined to the access it declares.")
    } else {
        fact(Mark::Risk, "Not sandboxed. This snap has full access to your system.")
    }]
}

/// What to say before the first install from a source where nobody checks what is
/// published and nothing holds the app in: a title and the explanation. `None` for
/// the sources that need no such word.
pub fn before_first_install(kind: SourceKind) -> Option<(String, String)> {
    let text = match kind {
        SourceKind::Aur => "The AUR is not a store. It holds build scripts that Arch users share with each other, and nobody reviews them before they appear. The script runs on this computer and installs with administrator rights. Install only what you trust.".to_string(),
        SourceKind::GitHub | SourceKind::GitLab | SourceKind::Codeberg => format!(
            "{} has no review process. The file comes straight from the developer and runs without a sandbox, so it can do whatever you can. Install only what you trust.",
            kind.label()
        ),
        SourceKind::Torrent => "Nobody reviews a torrent, and anyone can make one and name it anything. The download is checked against the torrent, which does not prove the files are what their names say. Programs from torrents are a common way for malware to spread. Open only what you trust.".to_string(),
        SourceKind::Own => "This app is on a list you added yourself. Nobody but the list's keeper vouches for it, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        SourceKind::Recipe => "Crumpet Store fetches this app from its maker's website by following a shared recipe. Nobody checks the app itself, and it runs without a sandbox, so it can do whatever you can. Install only what you trust.".to_string(),
        _ => return None,
    };
    let title = match kind {
        SourceKind::Torrent => "Your first torrent".to_string(),
        _ => format!("Your first install from {}", kind.label()),
    };
    Some((title, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [SourceKind; 22] = [
        SourceKind::Torrent,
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
            let facts = of_source(kind, "Arch Linux");
            assert_eq!(facts.len(), 5, "{kind:?}");
            assert!(facts.iter().all(|fact| fact.text.ends_with('.')), "{kind:?}");
        }
        // Whoever does a thing is named: the system for its own packages, the store
        // for what it hands over.
        let said = |kind| of_source(kind, "Arch Linux").into_iter().map(|fact| fact.text).collect::<Vec<_>>();
        assert_eq!(said(SourceKind::Pacman)[0], "Arch Linux's packagers review every package.");
        assert_eq!(said(SourceKind::Pacman)[2], "Signed by Arch Linux and checked before it is installed.");
        assert_eq!(said(SourceKind::Flathub)[2], "Signed by Flathub and checked before it is installed.");
        assert_eq!(said(SourceKind::Steam)[2], "The download is verified by Steam.");
        assert_eq!(said(SourceKind::Steam)[4], "Steam updates it.");
        assert_eq!(
            said(SourceKind::Codeberg)[1],
            "Codeberg does not build it. The file comes straight from the developer."
        );
    }

    #[test]
    fn a_word_comes_first_only_where_nobody_checks_and_nothing_holds_the_app_in() {
        for kind in ALL {
            let facts = of_source(kind, "Arch Linux");
            let unchecked = facts[0].mark == Mark::Risk || kind == SourceKind::Recipe;
            let loose = facts[3].mark == Mark::Risk;
            assert_eq!(before_first_install(kind).is_some(), unchecked && loose, "{kind:?}");
        }
        assert!(before_first_install(SourceKind::GitLab).unwrap().1.starts_with("GitLab has no review process."));
    }

    #[test]
    fn the_lines_follow_the_file_that_would_be_installed() {
        use crate::asset::{AssetInfo, TargetArch, TargetOs};
        use crate::model::{AppId, Asset};
        use crate::platform::{Os, Platform};
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let said = |name: &str, format: Format, own: Vec<Fact>, source: SourceKind| -> Vec<String> {
            let info = AssetInfo {
                format,
                os: TargetOs::Known(Os::Linux),
                arch: TargetArch::Any,
                libc: None,
                tv: false,
                debug: false,
            };
            let asset =
                Asset { name: name.to_string(), size: 1, url: String::new(), digest: None, info: Some(info.clone()) };
            let plan = install::plan(&asset, &info, &platform);
            let verdict = crate::compat::evaluate(&info, &platform);
            let option = InstallOption { asset, info, verdict, plan };
            let app = AppSummary::new(AppId::new(source, "owner/app"), "App".to_string());
            of_app(&app, Some(&option), own, "Debian").into_iter().map(|fact| fact.text).collect()
        };
        // A package for the system, from GitHub: administrator rights, the whole system.
        let deb = said("app.deb", Format::Deb, Vec::new(), SourceKind::GitHub);
        assert!(deb[3].starts_with("Not sandboxed. Installing it needs administrator rights"), "{deb:?}");
        assert_eq!(deb[4], "Crumpet Store updates it, based on your settings.");
        // An archive is only fetched.
        let archive = said("app.tar.gz", Format::Archive, Vec::new(), SourceKind::GitHub);
        assert_eq!(archive[3], "Not sandboxed. It can access your files and anything else you can.");
        assert_eq!(archive[4], "Crumpet Store downloads new versions. You unpack and run them yourself.");
        // A snap's own confinement takes the place of the Snap Store's general line.
        let snap = said("app", Format::SnapStore, of_snap("classic"), SourceKind::Snap);
        assert_eq!(snap.len(), 5);
        assert_eq!(snap[3], "Not sandboxed. This snap has full access to your system.");
        assert_eq!(snap[4], "Updates by itself in the background. You do not need to do anything.");
        assert!(of_snap("strict")[0].text.starts_with("Sandboxed.") && of_snap("").is_empty());
    }

    #[test]
    fn a_flatpak_says_what_it_may_reach() {
        let asks = |files: &[&str], devices: &[&str], shared: &[&str]| -> (Mark, Vec<(Mark, &'static str, String)>) {
            let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<String>>();
            let mut facts = of_flatpak(&owned(files), &owned(devices), &owned(shared));
            assert_eq!(facts.len(), 1, "one fact, with the permissions under it");
            let fact = facts.remove(0);
            assert_eq!(fact.text, "Sandboxed. It can reach only what it has permission for.");
            (fact.mark, fact.permissions.into_iter().map(|p| (p.mark, p.about, p.text)).collect())
        };
        // All files and every device: sandboxed in name, and said to be worth a look.
        let (mark, wide) = asks(&["xdg-config/GIMP:create", "host"], &["all"], &["ipc", "network"]);
        assert_eq!(mark, Mark::Note);
        assert_eq!(
            wide,
            [
                (Mark::Risk, "Files", "It can read and change all your files.".to_string()),
                (Mark::Note, "Network", "It can use the network.".to_string()),
                (Mark::Note, "Devices", "It can use every device, such as the camera.".to_string()),
            ]
        );
        assert_eq!(asks(&["home:ro"], &["dri"], &[]).1[0].2, "It can read all your files.");
        // Some folders, no network.
        let (mark, some) = asks(&["xdg-download", "/tmp"], &[], &[]);
        assert_eq!(mark, Mark::Good);
        assert_eq!(
            some[0],
            (Mark::Note, "Files", "It can reach some of your folders, such as Downloads or Pictures.".to_string())
        );
        assert_eq!(some[1], (Mark::Good, "Network", "It cannot use the network.".to_string()));
        // Its own settings folder is not one of the person's.
        assert_eq!(asks(&["xdg-config/app:create"], &["dri"], &[]).1[0].2, "It can only open the files you choose.");
    }
}
