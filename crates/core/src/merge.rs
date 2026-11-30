//! One app, several sources.
//!
//! The same program is often in a distribution's repository, on Flathub and on its
//! own release page. Shown as three results it looks like three apps. This groups
//! what a search found so each app appears once, with its sources to choose between.
//!
//! No source says "this is the same app as that one over there", so it is judged from
//! names, cautiously: two entries are the same app when their names agree and nothing
//! suggests otherwise. Two unrelated people's projects that happen to share a name are
//! the case to avoid, so code hosts are held to a stricter test than curated catalogs.

use crate::model::{AppSummary, SourceKind};

/// An app as one result: the entry to show, and the same app from other sources.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub lead: AppSummary,
    pub others: Vec<AppSummary>,
    /// Why `lead` is the one shown, kept as the choice is made so that the page
    /// can say it and not guess at it afterwards.
    pub why: Why,
}

/// Why one source of an app is shown ahead of its others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Why {
    /// It stood highest in the search's ranking.
    #[default]
    Ranked,
    /// It stood lower, but installs the app, where the one above it would have
    /// left the person a file to unpack and set up.
    Easier,
}

impl Why {
    /// The reason in a sentence, for the page of the app.
    pub fn sentence(self) -> &'static str {
        match self {
            Why::Ranked => "This source is shown first because it matched your search best: how close its name is, and how many people use it there. That is an order, not a verdict on the others.",
            Why::Easier => "This source is shown first because it installs the app for you. Another came higher in the search, but would have left you a file to unpack and set up yourself.",
        }
    }
}

/// What is said instead where the store's own list of well-known apps names this
/// source as the one for a system like this.
pub const RECOMMENDED: &str = "This source is shown first because it is the one Bilby's own list of well-known apps names for a system like this.";

impl Group {
    /// Every entry, the one shown first.
    pub fn members(&self) -> impl Iterator<Item = &AppSummary> {
        std::iter::once(&self.lead).chain(self.others.iter())
    }
}

/// Letters and digits only, lower-cased: "VLC media player" and "vlc" differ, but
/// "Free-Tube" and "freetube" do not.
fn squash(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The names an app goes by: what it is called, and the last part of its id
/// (`org.videolan.VLC`, `VideoLAN.VLC` and `videolan/vlc` all end in "vlc").
fn names(app: &AppSummary) -> Vec<String> {
    let tail = app.id.key.rsplit(['/', '.']).next().unwrap_or(&app.id.key);
    let mut names = vec![squash(&app.name), squash(tail)];
    names.retain(|n| n.chars().count() >= 3);
    names.dedup();
    names
}

/// Who a code-host project belongs to: the part of its id before the name.
fn owner(app: &AppSummary) -> String {
    squash(app.id.key.rsplit_once('/').map(|(owner, _)| owner).unwrap_or(""))
}

/// The store's own lists say these two are one app at two sources: both are ids of
/// one well-known app (`essentials`), of one app of a kind (`alike`), or carry the
/// same name among the ways to use one service (`related`). A person's judgement,
/// which no likeness of names is needed for: "heroic-games-launcher-bin" on the
/// AUR and "Heroic" on Flathub.
pub fn known_same(a: &crate::model::AppId, b: &crate::model::AppId) -> bool {
    let (a, b) = (a.to_string(), b.to_string());
    let both = |ids: &mut dyn Iterator<Item = &String>| {
        let mut found = (false, false);
        for id in ids {
            found.0 |= id.eq_ignore_ascii_case(&a);
            found.1 |= id.eq_ignore_ascii_case(&b);
        }
        found.0 && found.1
    };
    crate::essentials::all().iter().any(|app| both(&mut app.ids.iter()))
        || crate::alike::groups().iter().flat_map(|group| &group.members).any(|member| both(&mut member.ids.iter()))
        || crate::related::families().iter().any(|family| {
            let label_of = |id: &str| family.members.iter().find(|m| m.id.eq_ignore_ascii_case(id)).map(|m| &m.label);
            matches!((label_of(&a), label_of(&b)), (Some(one), Some(other)) if one == other)
        })
}

/// Could these two entries be one app from two sources?
pub fn same_app(a: &AppSummary, b: &AppSummary) -> bool {
    // A source lists each app once; two entries from it are two apps.
    if a.id.source == b.id.source {
        return false;
    }
    // What the store's own lists say comes before any guessing from names.
    if known_same(&a.id, &b.id) {
        return true;
    }
    // A website is not a program: Plex's site and Plex's desktop app are two things to
    // choose between, not one app from two places.
    if a.id.source == SourceKind::Web || b.id.source == SourceKind::Web {
        return false;
    }
    let (names_a, names_b) = (names(a), names(b));
    let Some(shared) = names_a.iter().find(|n| names_b.contains(n)) else { return false };
    match (a.id.source.is_forge(), b.id.source.is_forge()) {
        // Catalogs are curated: one app per name. Agreement on the name is enough.
        (false, false) => true,
        // Two code hosts: the same owner's project, or one says it mirrors the other.
        (true, true) => {
            let mirror = |app: &AppSummary| app.summary.to_lowercase().contains("mirror");
            owner(a) == owner(b) || mirror(a) || mirror(b)
        }
        // A project and a catalog entry: anyone can name a repository "vlc". It counts
        // when the owner's name is part of the story, or the project is plainly the
        // well-known one.
        _ => {
            let forge = if a.id.source.is_forge() { a } else { b };
            let owner = owner(forge);
            let related = owner.len() >= 3 && (owner.contains(shared.as_str()) || shared.contains(owner.as_str()));
            related || forge.popularity.unwrap_or(0) >= 500
        }
    }
}

/// Group results, keeping their order: each group stands where its best-placed entry
/// stood, and that entry leads it.
pub fn group(apps: Vec<AppSummary>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for app in apps {
        // The same app must agree with everything already in the group, so a chain of
        // near-misses cannot pull unrelated things together.
        let home =
            groups.iter_mut().find(|g| g.members().all(|m| m.id.source != app.id.source) && same_app(&g.lead, &app));
        match home {
            Some(group) => group.others.push(app),
            None => groups.push(Group { lead: app, others: Vec::new(), why: Why::Ranked }),
        }
    }
    // An entry that only hands over a file to unpack and set up by hand does not lead
    // when the same app can be installed properly from another source: Jellyfin's own
    // page has a zip for Linux, Flathub has the app.
    for group in &mut groups {
        if by_hand(&group.lead) {
            if let Some(easier) = group.others.iter().position(|other| !by_hand(other) && runs_here(other)) {
                std::mem::swap(&mut group.lead, &mut group.others[easier]);
                group.why = Why::Easier;
            }
        }
    }
    groups
}

/// Does installing this entry leave the person with a file to unpack and set up
/// themselves?
fn by_hand(app: &AppSummary) -> bool {
    use crate::asset::Format;
    let label = app.install_label.as_deref().unwrap_or("");
    [Format::Archive, Format::Binary, Format::ApkBundle].iter().any(|format| label.starts_with(format.label()))
}

fn runs_here(app: &AppSummary) -> bool {
    app.install_label.as_deref() != Some(crate::catalog::NOT_HERE)
}

/// How to say where an entry comes from when choosing between sources.
pub fn source_label(app: &AppSummary) -> String {
    match app.id.source {
        // A repository package says which repository.
        SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper => {
            app.origin.clone().unwrap_or_else(|| app.id.source.label().to_string())
        }
        other => other.label().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppId;

    fn app(id: &str, name: &str) -> AppSummary {
        AppSummary::new(AppId::parse(id).unwrap(), name)
    }

    #[test]
    fn one_app_from_several_catalogs_is_one_result() {
        let found = vec![
            app("apt:vlc", "vlc"),
            app("flathub:org.videolan.VLC", "VLC"),
            app("snap:vlc", "VLC"),
            app("winget:VideoLAN.VLC", "VLC media player"),
            app("flathub:org.videolan.VLC.Plugin.bdj", "BDJ plugin"),
            app("apt:vlc-plugin-qt", "vlc-plugin-qt"),
        ];
        let groups = group(found);
        assert_eq!(groups.len(), 3, "the plugins are their own things");
        assert_eq!(groups[0].lead.id.to_string(), "apt:vlc", "the best-placed entry leads");
        let others: Vec<String> = groups[0].others.iter().map(|a| a.id.to_string()).collect();
        assert_eq!(others, ["flathub:org.videolan.VLC", "snap:vlc", "winget:VideoLAN.VLC"]);
    }

    #[test]
    fn a_file_to_set_up_by_hand_gives_way_to_a_proper_install() {
        let labelled = |id: &str, name: &str, label: &str| {
            let mut entry = app(id, name);
            entry.install_label = Some(label.to_string());
            entry
        };
        let zip = labelled("github:jellyfin/jellyfin-desktop", "jellyfin-desktop", "Portable archive · x86_64");
        let flatpak = labelled("flathub:org.jellyfin.JellyfinDesktop", "Jellyfin Desktop", "Flatpak");
        let groups = group(vec![zip.clone(), flatpak.clone()]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].lead.id.to_string(), "flathub:org.jellyfin.JellyfinDesktop");
        assert_eq!(groups[0].others[0].id.to_string(), "github:jellyfin/jellyfin-desktop");
        assert_eq!(groups[0].why, Why::Easier, "and why it leads is kept");
        // Not for one that does not run here, and not when the first entry installs itself.
        let elsewhere = labelled("flathub:org.jellyfin.JellyfinDesktop", "Jellyfin Desktop", crate::catalog::NOT_HERE);
        assert_eq!(group(vec![zip, elsewhere])[0].lead.id.to_string(), "github:jellyfin/jellyfin-desktop");
        let appimage = labelled("github:jellyfin/jellyfin-desktop", "jellyfin-desktop", "AppImage · x86_64");
        let ranked = group(vec![appimage, flatpak]);
        assert_eq!(ranked[0].lead.id.to_string(), "github:jellyfin/jellyfin-desktop");
        assert_eq!(ranked[0].why, Why::Ranked);
    }

    #[test]
    fn what_the_stores_own_lists_call_one_app_is_one_result_whatever_its_names() {
        let aur = app("aur:heroic-games-launcher-bin", "heroic-games-launcher-bin");
        let flathub = app("flathub:com.heroicgameslauncher.hgl", "Heroic");
        assert!(same_app(&aur, &flathub), "the list of ways to use Epic Games names both as Heroic");
        let groups = group(vec![flathub, aur, app("aur:rare", "rare")]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].others.len(), 1);
        // Two apps of one service that are not the same app stay two.
        assert!(!same_app(&app("aur:rare", "rare"), &app("flathub:com.heroicgameslauncher.hgl", "Heroic")));
    }

    #[test]
    fn a_website_is_never_one_of_a_programs_sources() {
        let site = app("web:plex.tv", "Plex");
        let program = app("flathub:tv.plex.PlexDesktop", "Plex");
        assert!(!same_app(&site, &program) && !same_app(&program, &site));
        assert_eq!(group(vec![site, program]).len(), 2, "two things to choose between, both listed");
    }

    #[test]
    fn a_repository_that_merely_shares_a_name_is_not_merged() {
        let package = app("apt:notes", "notes");
        let stranger = app("github:someone/notes", "notes");
        assert!(!same_app(&package, &stranger), "anyone can call a repository 'notes'");
        // The owner's name ties it to the app, or it is plainly the well-known project.
        let own = app("github:notes-app/notes", "notes");
        assert!(same_app(&package, &own));
        let mut famous = app("github:someone/notes", "notes");
        famous.popularity = Some(12_000);
        assert!(same_app(&package, &famous));

        // Two code hosts: the same owner, or a stated mirror.
        let gitlab = app("gitlab:veloren/veloren", "veloren");
        let mut mirror = app("github:veloren/veloren", "veloren");
        assert!(same_app(&gitlab, &mirror));
        mirror = app("github:fan/veloren", "veloren");
        assert!(!same_app(&gitlab, &mirror));
        mirror.summary = "[mirror of https://gitlab.com/veloren/veloren]".into();
        assert!(same_app(&gitlab, &mirror));
    }

    #[test]
    fn short_and_different_names_stay_apart() {
        assert!(!same_app(&app("apt:fd", "fd"), &app("flathub:org.example.fd", "fd")), "two letters say too little");
        assert!(!same_app(&app("apt:fd-find", "fd-find"), &app("brew:fd", "fd")));
        assert!(!same_app(
            &app("flathub:net.veloren.veloren", "Veloren"),
            &app("flathub:net.veloren.airshipper", "Airshipper")
        ));
        // A group takes one entry per source.
        let groups = group(vec![app("apt:vlc", "vlc"), app("snap:vlc", "VLC"), app("snap:vlc-other", "VLC")]);
        assert_eq!(groups.len(), 2);
    }
}
