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
    /// It stood lower, but is made for this system, where the one above it is a
    /// Windows build that would run through Proton.
    Native,
}

impl Why {
    /// The reason in a sentence, for the page of the app.
    pub fn sentence(self) -> &'static str {
        match self {
            Why::Ranked => "This source is shown first because it matched your search best: how close its name is, and how many people use it there. That is an order, not a verdict on the others.",
            Why::Easier => "This source is shown first because it installs the app for you. Another came higher in the search, but would have left you a file to unpack and set up yourself.",
            Why::Native => "This source is shown first because it is made for this system. Another came higher in the search, but is made for Windows and would run here through Proton.",
        }
    }
}

/// What is said instead where the store's own list of well-known apps names this
/// source as the one for a system like this.
pub const RECOMMENDED: &str = "This source is shown first because it is the one Crumpet Store's own list of well-known apps names for a system like this.";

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
    // A code host's project is named whole: "lazy.nvim" is not "nvim".
    let tail = match app.id.source.is_forge() {
        true => app.id.key.rsplit('/').next(),
        false => app.id.key.rsplit(['/', '.']).next(),
    }
    .unwrap_or(&app.id.key);
    let mut names = vec![squash(&app.name), squash(tail)];
    names.retain(|n| n.chars().count() >= 3);
    names.dedup();
    names
}

/// What a torrent's title calls the app, squashed: the words before its version,
/// a bracket, or a word about the build (`VLC.Media.Player.3.0.20.x64 [FileCR]` is
/// "vlcmediaplayer", "Blender 4.2 Linux" is "blender").
fn torrent_stem(title: &str) -> String {
    squash(&torrent_words(title).join(" "))
}

/// Does a torrent's title name this app: its name, perhaps followed only by words that
/// say what kind of program it is ("VLC media player" for VLC, not "VLC skins pack")?
fn torrent_names(title: &str, app: &AppSummary) -> bool {
    const KIND_WORDS: &[&str] =
        &["media", "player", "browser", "editor", "studio", "app", "desktop", "client", "suite", "launcher"];
    let words = torrent_words(title);
    let names = names(app);
    (1..=words.len()).any(|k| {
        names.contains(&squash(&words[..k].join(" "))) && words[k..].iter().all(|w| KIND_WORDS.contains(&w.as_str()))
    })
}

/// The words of a torrent's title before its version, a bracket, or a word about the build.
fn torrent_words(title: &str) -> Vec<String> {
    const BUILD_WORDS: &[&str] = &[
        "setup",
        "installer",
        "install",
        "portable",
        "x64",
        "x86",
        "x86_64",
        "amd64",
        "arm64",
        "64bit",
        "32bit",
        "win",
        "win32",
        "win64",
        "windows",
        "linux",
        "mac",
        "macos",
        "osx",
        "final",
        "repack",
        "crack",
        "cracked",
        "keygen",
        "patch",
        "multilingual",
        "multi",
        "full",
        "retail",
        "iso",
        "appimage",
        "deb",
        "rpm",
        "flatpak",
        "snap",
    ];
    let lower = title.to_lowercase();
    let before = lower.split(['(', '[', '{']).next().unwrap_or("");
    let mut words = Vec::new();
    for word in
        before.split(|c: char| c.is_whitespace() || matches!(c, '_' | '.' | '-' | '+')).filter(|w| !w.is_empty())
    {
        let version = word.starts_with(|c: char| c.is_ascii_digit())
            || (word.starts_with('v') && word[1..].starts_with(|c: char| c.is_ascii_digit()));
        if version || BUILD_WORDS.contains(&word) {
            break;
        }
        words.push(word.to_string());
    }
    words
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

/// Regions a game is published for one by one in winget ("RiotGames.LeagueOfLegends.EUW"):
/// one game, which Crumpet Store shows once.
const REGIONS: &[&str] = &[
    "EUW", "EUNE", "NA", "BR", "LAN", "LAS", "OCE", "RU", "TR", "JP", "KR", "PBE", "SG", "PH", "TW", "VN", "TH", "ME",
];

/// The winget id without its region or its version line, for a package published once
/// per region ("RiotGames.LeagueOfLegends.EUW") or per major version ("GIMP.GIMP.3").
fn regional_stem(app: &AppSummary) -> Option<&str> {
    if app.id.source != SourceKind::Winget {
        return None;
    }
    let (stem, last) = app.id.key.rsplit_once('.')?;
    let line = !last.is_empty() && last.len() <= 2 && last.chars().all(|c| c.is_ascii_digit());
    (stem.contains('.') && (REGIONS.contains(&last) || line)).then_some(stem)
}

/// The winget id as the app it is one package of: its stem where it has one, else
/// itself ("GIMP.GIMP" is the app "GIMP.GIMP.3" is a version line of).
fn winget_app(app: &AppSummary) -> Option<&str> {
    (app.id.source == SourceKind::Winget).then(|| regional_stem(app).unwrap_or(&app.id.key))
}

/// Could these two entries be one app from two sources?
pub fn same_app(a: &AppSummary, b: &AppSummary) -> bool {
    // A source lists each app once; two entries from it are two apps, but for one
    // game published once per region.
    if a.id.source == b.id.source {
        // Torrents of one app, as their titles call it: one card with each as a source.
        if a.id.source == SourceKind::Torrent {
            let stem = torrent_stem(&a.name);
            return stem.chars().count() >= 3 && stem == torrent_stem(&b.name);
        }
        let regional = regional_stem(a).is_some() || regional_stem(b).is_some();
        return regional
            && winget_app(a).is_some_and(|stem| winget_app(b).is_some_and(|other| stem.eq_ignore_ascii_case(other)));
    }
    // What the store's own lists say comes before any guessing from names.
    if known_same(&a.id, &b.id) {
        return true;
    }
    // A list of the person's own is its own thing, whatever it calls its entries.
    if a.id.source == SourceKind::Own || b.id.source == SourceKind::Own {
        return false;
    }
    // A website is not a program: Plex's site and Plex's desktop app are two things to
    // choose between, not one app from two places.
    if a.id.source == SourceKind::Web || b.id.source == SourceKind::Web {
        return false;
    }
    // A torrent whose title names the app is offered as one more source of it, as the
    // maintainer chose. Only its name ties it to the app: it never leads the card (see
    // `group`), and its page says that anyone can name a torrent anything.
    if a.id.source == SourceKind::Torrent || b.id.source == SourceKind::Torrent {
        let (torrent, other) = if a.id.source == SourceKind::Torrent { (a, b) } else { (b, a) };
        return torrent_names(&torrent.name, other);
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
        let home = groups.iter_mut().find(|g| g.members().all(|m| same_app(m, &app)));
        match home {
            Some(group) => group.others.push(app),
            None => groups.push(Group { lead: app, others: Vec::new(), why: Why::Ranked }),
        }
    }
    // One app's card is of the kinds any of its sources files it under: Steam may say
    // what kind of game it is where Flathub does not.
    for group in &mut groups {
        let said: Vec<crate::categories::map::Filed> = group
            .others
            .iter()
            .flat_map(|other| {
                let game = other.game_kind;
                other.categories.iter().map(move |key| crate::categories::map::Filed { category: Some(key), game })
            })
            .collect();
        crate::categories::map::file(&mut group.lead, said);
    }
    // A Windows build does not lead where the same app is made for this system: GIMP
    // from Flathub, not GIMP's Windows installer through Proton. (On Windows the
    // others cannot run, so nothing changes there.)
    for group in &mut groups {
        if windows_build(&group.lead) {
            let native = |other: &&AppSummary| !windows_build(other) && runs_here(other) && !by_hand(other);
            if let Some(native) = group.others.iter().position(|other| native(&other)) {
                std::mem::swap(&mut group.lead, &mut group.others[native]);
                group.why = Why::Native;
            }
        }
    }
    // An entry that only hands over a file to unpack and set up by hand does not lead
    // when the same app can be installed properly from another source: Jellyfin's own
    // page has a zip for Linux, Flathub has the app.
    for group in &mut groups {
        if by_hand(&group.lead) || group.lead.id.source == SourceKind::Torrent {
            // (Never a torrent: it is not installed for the person either.)
            let easier =
                |other: &&AppSummary| !by_hand(other) && runs_here(other) && other.id.source != SourceKind::Torrent;
            if let Some(easier) = group.others.iter().position(|other| easier(&other)) {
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

/// Is this entry a Windows program (a winget package, an installer)?
fn windows_build(app: &AppSummary) -> bool {
    use crate::asset::Format;
    let label = app.install_label.as_deref().unwrap_or("");
    app.id.source == SourceKind::Winget
        || [Format::Exe, Format::Msi, Format::Msix, Format::WingetPackage].iter().any(|f| label.starts_with(f.label()))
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
        // One of a game's regional packages says which region.
        // One of a game's regional packages says which region; one of an app's version
        // lines, which version.
        SourceKind::Winget => match (regional_stem(app), app.id.key.rsplit_once('.')) {
            (Some(_), Some((_, region))) => format!("{} · {region}", SourceKind::Winget.label()),
            _ => SourceKind::Winget.label().to_string(),
        },
        // Several torrents of one app are told apart by the version their titles
        // give, else by where they were found.
        SourceKind::Torrent => match (torrent_version(&app.name), app.author.trim()) {
            (Some(version), _) => format!("Torrent · {version}"),
            (None, "") => "Torrent".to_string(),
            (None, site) => format!("Torrent · {site}"),
        },
        other => other.label().to_string(),
    }
}

/// The version a torrent's title gives: "Audacity 2.4.2 (x64)" is 2.4.2.
fn torrent_version(title: &str) -> Option<String> {
    // Some titles join their words with dots ("VLC.Media.Player.3.0.20.x64"): the
    // version is the first run of two or more numbers among the parts.
    let number = |part: &str| {
        let part = part.strip_prefix(['v', 'V']).unwrap_or(part);
        !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())
    };
    title.split(|c: char| c.is_whitespace() || matches!(c, '_' | '-' | '(' | ')' | '[' | ']')).find_map(|word| {
        let parts: Vec<&str> = word.split('.').collect();
        let start = (0..parts.len()).find(|&i| number(parts[i]) && parts.get(i + 1).is_some_and(|p| number(p)))?;
        let run: Vec<&str> = parts[start..].iter().take_while(|p| number(p)).copied().collect();
        Some(run.join(".").trim_start_matches(['v', 'V']).to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppId;

    fn app(id: &str, name: &str) -> AppSummary {
        AppSummary::new(AppId::parse(id).unwrap(), name)
    }

    #[test]
    fn a_torrent_named_for_an_app_is_one_more_source_of_it_and_never_leads() {
        let mut vlc = app("flathub:org.videolan.VLC", "VLC");
        vlc.install_label = Some("Flathub app".into());
        // The torrent with most people stands first among the results, yet the card is
        // led by the store's own entry.
        let torrent = app("torrent:abc", "VLC.Media.Player.3.0.20.x64 [FileCR]");
        let another = app("torrent:def", "vlc media player v3.0.21 Linux");
        let skins = app("torrent:ghi", "VLC skins pack 2024");
        let own = app("own:workshop/vlc", "VLC");
        let groups = group(vec![torrent, vlc.clone(), another, skins, own]);
        let ids = |g: &Group| g.members().map(|m| m.id.to_string()).collect::<Vec<_>>();
        assert_eq!(groups.len(), 3, "{:?}", groups.iter().map(ids).collect::<Vec<_>>());
        assert_eq!(groups[0].lead.id, vlc.id);
        assert_eq!(ids(&groups[0]), ["flathub:org.videolan.VLC", "torrent:abc", "torrent:def"]);
        // Something else with the name in it, and one's own list, stand by themselves.
        assert_eq!(ids(&groups[1]), ["torrent:ghi"]);
        assert_eq!(ids(&groups[2]), ["own:workshop/vlc"]);
        // What a title calls the app.
        assert_eq!(torrent_stem("Blender 4.2 Linux x64"), "blender");
        assert_eq!(torrent_stem("GIMP_Portable_2.10"), "gimp");
        assert_eq!(torrent_stem("2048 the game"), "");
        // Told apart on the card by their versions, else by where they were found.
        assert_eq!(source_label(&groups[0].others[0]), "Torrent · 3.0.20");
        let mut archive = app("torrent:jkl", "VLC for old Macs");
        archive.author = "Internet Archive".into();
        assert_eq!(source_label(&archive), "Torrent · Internet Archive");
        // A plugin for Neovim, much starred, is not Neovim: its name is "lazy.nvim".
        let neovim = app("flathub:io.neovim.nvim", "Neovim");
        let mut lazy = app("github:folke/lazy.nvim", "lazy.nvim");
        lazy.popularity = Some(16_000);
        assert_eq!(group(vec![neovim, lazy]).len(), 2);
    }

    #[test]
    fn a_new_entry_must_agree_with_every_member_of_a_group() {
        // A (Flathub "Bar", id ending "Foo") and B (winget "Bar") are one app. C (a snap
        // called "Foo") shares a name with A only: it does not join through A.
        let a = app("flathub:org.app.Foo", "Bar");
        let b = app("winget:Someone.Bar", "Bar");
        let c = app("snap:foo", "Foo");
        let groups = group(vec![a, b, c]);
        assert_eq!(groups.len(), 2, "{:?}", groups.iter().map(|g| g.members().count()).collect::<Vec<_>>());
    }

    #[test]
    fn a_game_published_once_per_region_is_one_result() {
        let regions = ["EUW", "NA", "JP", "KR", "BR", "TR"];
        let apps: Vec<AppSummary> = regions
            .iter()
            .map(|r| app(&format!("winget:RiotGames.LeagueOfLegends.{r}"), "League of Legends"))
            .collect();
        let groups = group(apps);
        assert_eq!(groups.len(), 1, "six regional packages, one game");
        assert_eq!(source_label(&groups[0].others[0]), format!("{} · NA", SourceKind::Winget.label()));
        // A version line is one app too: GIMP and GIMP 3.
        let gimp = group(vec![
            app("winget:GIMP.GIMP", "GIMP"),
            app("winget:GIMP.GIMP.3", "GIMP"),
            app("winget:GIMP.GIMP.2", "GIMP"),
        ]);
        assert_eq!(gimp.len(), 1);
        // A channel is not a region: Firefox's ESR is its own thing.
        assert_eq!(
            group(vec![app("winget:Mozilla.Firefox", "Firefox"), app("winget:Mozilla.Firefox.ESR", "Firefox ESR")])
                .len(),
            2
        );
    }

    #[test]
    fn a_windows_build_does_not_lead_where_the_app_is_made_for_this_system() {
        let mut windows = app("winget:GIMP.GIMP", "GIMP");
        windows.install_label = Some("winget package".into());
        let mut flathub = app("flathub:org.gimp.GIMP", "GIMP");
        flathub.install_label = Some("Flathub app".into());
        let groups = group(vec![windows, flathub]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].lead.id.to_string(), "flathub:org.gimp.GIMP");
        assert_eq!(groups[0].why, Why::Native);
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
