//! Apps that are different ways to use the same service.
//!
//! VacuumTube, FreeTube and NewPipe are not YouTube, but someone looking for YouTube is
//! looking for one of them, and which one depends on the device. No source records
//! that relationship, so it is kept by hand in `data/related.json`: a family per
//! service, its members in order of preference. The store shows a family as one app
//! and lets the person pick a version.
//!
//! Anything not made by the service's owner is marked unofficial wherever it is shown.

use crate::model::{AppId, SourceKind};
use crate::platform::{FormFactor, Os, Platform};
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize)]
pub struct Family {
    /// The service, as people call it: "YouTube".
    pub name: String,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Member {
    pub id: String,
    /// What this version is called: "VacuumTube".
    pub label: String,
    /// A few words on what kind of version it is.
    #[serde(default)]
    pub note: String,
    /// Made by the service's owner.
    #[serde(default)]
    pub official: bool,
    /// The systems it runs on (`linux`, `windows`, `macos`, `android`, `ios`). Empty
    /// for one that runs wherever its source is offered.
    #[serde(default)]
    pub os: Vec<String>,
    /// The kinds of device it is made for (`desktop`, `mobile`, `tv`). Empty for any.
    #[serde(default)]
    pub form: Vec<String>,
    /// Made to be used on a TV screen with a remote (Plex HTPC), though it may run
    /// elsewhere too.
    #[serde(default, rename = "tv")]
    pub made_for_tv: bool,
    /// A Windows program that is the way to use the service on Linux too, run
    /// through Proton: a launcher for Windows games, which the service's website or
    /// others' apps do not stand in for (Battle.net). Any other Windows program of
    /// the service's goes after everything else on Linux.
    #[serde(default)]
    pub proton: bool,
    /// An app for many services' games (Lutris, Bottles; Heroic beside GOG): offered
    /// as a way to use this service, but its own page is about itself, not one of
    /// this service's versions (see `family_of`).
    #[serde(default)]
    pub shared: bool,
    /// Someone else's package of one of the service's own apps (Epic's Linux
    /// launcher, as volunteers put it on Flathub), by that app's id. It stands
    /// where that app stands, just after it, and is still not the owner's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub same_as: String,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    families: Vec<Family>,
}

/// The bundled list. A broken file means no families, not a store that will not start.
pub fn families() -> &'static [Family] {
    static LIST: OnceLock<Vec<Family>> = OnceLock::new();
    LIST.get_or_init(|| parse(include_str!("../data/related.json")))
}

pub fn parse(json: &str) -> Vec<Family> {
    let mut families = serde_json::from_str::<File>(json).map(|f| f.families).unwrap_or_default();
    for family in &mut families {
        // Only ids the store could open are kept.
        family.members.retain(|m| AppId::parse(&m.id).is_some_and(|id| crate::model::valid_key(id.source, &id.key)));
    }
    families.retain(|f| !f.name.trim().is_empty() && !f.members.is_empty());
    families
}

/// The family an app belongs to, if any. Being listed as one way among others to
/// use a service (`Member::shared`) does not make an app one of its versions:
/// Lutris's page is not a page of Battle.net's.
pub fn family_of<'a>(list: &'a [Family], id: &str) -> Option<&'a Family> {
    list.iter().find(|family| family.members.iter().any(|m| !m.shared && m.id.eq_ignore_ascii_case(id)))
}

/// A family whose name is what was searched for ("youtube", "You Tube").
pub fn family_named<'a>(list: &'a [Family], query: &str) -> Option<&'a Family> {
    let squash =
        |text: &str| -> String { text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() };
    let query = squash(query);
    (query.len() >= 3).then(|| list.iter().find(|family| squash(&family.name) == query)).flatten()
}

impl Family {
    /// The members this device can use, in the family's order: those whose source
    /// applies here and that are made for this system and kind of device.
    pub fn here(&self, sources: &[SourceKind], platform: &Platform) -> Vec<&Member> {
        let os = match platform.os {
            Os::Linux => "linux",
            Os::Windows => "windows",
            Os::MacOs => "macos",
            Os::Android => "android",
            Os::Ios => "ios",
        };
        let form = match platform.form_factor {
            FormFactor::Desktop => "desktop",
            FormFactor::Mobile => "mobile",
            FormFactor::Tv => "tv",
        };
        let fits =
            |wanted: &[String], have: &str| wanted.is_empty() || wanted.iter().any(|w| w.eq_ignore_ascii_case(have));
        let mut here: Vec<&Member> = self
            .members
            .iter()
            .filter(|m| AppId::parse(&m.id).is_some_and(|id| sources.contains(&id.source)))
            .filter(|m| fits(&m.os, os) && fits(&m.form, form))
            .collect();
        // On a TV the order is by what suits one: the service's own TV app, then its
        // website, then its other apps, and last the apps others made.
        // On a TV, what suits one; on a computer or a phone, the service's own app
        // before its website (Plex's desktop app, not plex.tv in a browser window).
        // Among those that stand equal, what is made for this system comes before a
        // program for another one that is only run here through a translation:
        // Epic's own Linux launcher before its Windows one. But the service's own
        // Windows program still comes before its website and others' apps: on Linux,
        // Battle.net is Blizzard's launcher run through Proton.
        here.sort_by_key(|m| self.standing(m, platform));
        here
    }

    /// Whose place a member takes in the order: the app it is a package of, where
    /// it is one (`same_as`), else its own.
    fn stands_for<'a>(&'a self, member: &'a Member) -> &'a Member {
        Some(member.same_as.as_str())
            .filter(|of| !of.is_empty())
            .and_then(|of| self.members.iter().find(|m| m.id.eq_ignore_ascii_case(of)))
            .unwrap_or(member)
    }

    /// Where a member stands among the ways of using the service on this device, as
    /// [`here`](Self::here) orders them; members that stand equal are equally good.
    pub fn standing(&self, member: &Member, platform: &Platform) -> (u8, bool, usize) {
        let place = self.place_of(member);
        let like = self.stands_for(member);
        let rank = match platform.form_factor {
            FormFactor::Tv => like.rank_on_tv(),
            _ => like.rank_off_tv(),
        };
        let foreign = member.foreign_on(platform);
        // A Windows program on Linux goes after everything else (Spotify's, where
        // Spotify is made for Linux too; ChatGPT's, where its website does the
        // job), unless it is the way to use the service here (`proton`).
        let rank = if foreign && !member.proton { u8::MAX } else { rank };
        // Among the service's own, the order of the list, which puts the maker's own
        // download before others' packages of it; among others' apps, the search's.
        (rank, foreign, if like.official { place } else { 0 })
    }

    fn place_of(&self, member: &Member) -> usize {
        self.members.iter().position(|m| std::ptr::eq(m, member)).unwrap_or(usize::MAX)
    }

    /// The way of using the service this device should be offered first.
    pub fn first_here(&self, sources: &[SourceKind], platform: &Platform) -> Option<&Member> {
        self.here(sources, platform).into_iter().next()
    }
}

impl Member {
    /// Is this a program for another system, run on this one through a translation
    /// layer? A Windows program from winget's catalog, on Linux.
    pub fn foreign_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux && self.id.starts_with("winget:")
    }

    pub(crate) fn is_website(&self) -> bool {
        self.id.starts_with("web:")
    }

    /// Where it stands on a computer or a phone, lowest first: the service's own app
    /// for such a device, then its website, then its app for a TV, then others' apps.
    fn rank_off_tv(&self) -> u8 {
        match (self.official, self.is_website(), self.made_for_tv) {
            (true, false, false) => 0,
            (_, true, _) => 1,
            (true, false, true) => 2,
            (false, false, _) => 3,
        }
    }

    /// Where it stands on a TV, lowest first.
    fn rank_on_tv(&self) -> u8 {
        match (self.official, self.made_for_tv, self.is_website()) {
            (true, true, _) => 0,
            (_, _, true) => 1,
            (true, false, false) => 2,
            (false, _, false) => 3,
        }
    }
}

impl Family {
    /// The other ways to use the service, for the page of the member `id`. Each app
    /// is listed once, however many sources have it, and never the one being shown.
    ///
    /// The service's own apps (its website, its own program) list everything else:
    /// their other forms first, then the apps others made for it. An app someone
    /// else made lists only the service's own, which is where the rest are reached
    /// from; where this device has none of those, it lists the others instead.
    pub fn others(&self, id: &str, sources: &[SourceKind], platform: &Platform) -> Vec<&Member> {
        let here = self.here(sources, platform);
        let shown = self.members.iter().find(|m| m.id.eq_ignore_ascii_case(id));
        let mut others: Vec<&Member> = Vec::new();
        for member in here {
            let same_app = shown.is_some_and(|s| s.label == member.label);
            if !same_app && !others.iter().any(|m| m.label == member.label) {
                others.push(member);
            }
        }
        if shown.is_some_and(|s| !s.official) && others.iter().any(|m| m.official) {
            others.retain(|m| m.official);
        }
        others
    }
}

impl Member {
    /// "VacuumTube · Flathub · unofficial": which version, from where, and whose.
    pub fn describe(&self) -> String {
        let source = AppId::parse(&self.id).map(|id| id.source.label()).unwrap_or("");
        let whose = if self.official { "" } else { "  ·  unofficial" };
        format!("{}  ·  {source}{whose}", self.label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_list_is_sound() {
        let list = families();
        let youtube = family_named(list, "You Tube").expect("YouTube is on the list");
        assert!(youtube.members.len() >= 5);
        assert!(youtube.members.iter().all(|m| !m.label.is_empty()));
        assert_eq!(youtube.members.iter().filter(|m| m.official).count(), 1, "only YouTube's own site is official");
        assert_eq!(family_of(list, "flathub:rocks.shy.vacuumtube").map(|f| f.name.as_str()), Some("YouTube"));
        assert!(family_of(list, "github:lumen-labs/lumen").is_none());
        assert!(family_named(list, "yo").is_none() && family_named(list, "tube").is_none());
        // A package of the owner's app by someone else names an app of the owner's,
        // in the same family, and is not itself the owner's.
        for family in families() {
            for member in family.members.iter().filter(|m| !m.same_as.is_empty()) {
                assert!(!member.official, "{} is someone else's package", member.id);
                let of = family.members.iter().find(|m| m.id == member.same_as);
                assert!(of.is_some_and(|of| of.official), "{} names {}", member.id, member.same_as);
            }
        }
    }

    #[test]
    fn a_services_own_app_lists_the_rest_and_another_makers_app_lists_the_services_own() {
        let list = families();
        let platform = Platform::preset("linux-tv").unwrap();
        let sources = [SourceKind::Web, SourceKind::Flathub, SourceKind::GitHub];
        let names = |family: &str, id: &str, sources: &[SourceKind]| -> Vec<String> {
            let family = family_named(list, family).unwrap();
            family.others(id, sources, &platform).iter().map(|m| format!("{} ({})", m.label, m.id)).collect()
        };
        // YouTube's own site: the apps others made, each once, from the first source that has it.
        assert_eq!(
            names("youtube", "web:youtube.com", &sources),
            ["VacuumTube (flathub:rocks.shy.VacuumTube)", "FreeTube (flathub:io.freetubeapp.FreeTube)"]
        );
        // One of those: YouTube's own site, and not the other players.
        assert_eq!(names("youtube", "github:shy1132/VacuumTube", &sources), ["YouTube website (web:youtube.com)"]);
        // A service with a program of its own as well as a site: each lists the other,
        // and the apps others made.
        assert_eq!(
            names("discord", "flathub:com.discordapp.Discord", &sources),
            ["Discord website (web:discord.com)", "Vesktop (flathub:dev.vencord.Vesktop)"]
        );
        assert_eq!(
            names("discord", "web:discord.com", &sources),
            ["Discord app (flathub:com.discordapp.Discord)", "Vesktop (flathub:dev.vencord.Vesktop)"]
        );
        // Where the service's own cannot be used here, the others are still reachable.
        assert_eq!(
            names("youtube", "flathub:rocks.shy.VacuumTube", &[SourceKind::Flathub]),
            ["FreeTube (flathub:io.freetubeapp.FreeTube)"]
        );
    }

    #[test]
    fn every_member_is_told_apart_from_its_service_and_the_others() {
        for family in families() {
            for member in &family.members {
                assert_ne!(member.label, family.name, "{}: a label says which way of using it this is", member.id);
                assert!(!member.note.is_empty(), "{}: a few words on what it is", member.id);
            }
        }
        // Plex's own apps for a computer, a TV and music are all reached from its website.
        let plex = family_named(families(), "plex").unwrap();
        let platform = Platform::preset("linux-tv").unwrap();
        let others: Vec<&str> = plex
            .others("web:plex.tv", &[SourceKind::Web, SourceKind::Flathub], &platform)
            .iter()
            .map(|m| m.label.as_str())
            .collect();
        assert_eq!(others, ["Plex HTPC", "Plex for desktop", "Plexamp"], "its TV app first, on a TV");
    }

    #[test]
    fn every_listed_way_is_one_the_store_can_open() {
        // `parse` drops an id it could not open; none of the list's should be.
        let raw: serde_json::Value = serde_json::from_str(include_str!("../data/related.json")).unwrap();
        let written: usize =
            raw["families"].as_array().unwrap().iter().map(|f| f["members"].as_array().unwrap().len()).sum();
        assert_eq!(families().iter().map(|f| f.members.len()).sum::<usize>(), written);
    }

    #[test]
    fn an_app_for_many_services_games_is_not_a_version_of_any_one_of_them() {
        // Lutris and Bottles are listed among the ways to use Battle.net, GOG, EA and
        // others; Lutris's own page is Lutris's, not Battle.net's.
        assert!(family_of(families(), "flathub:net.lutris.Lutris").is_none());
        assert!(family_of(families(), "flathub:com.usebottles.bottles").is_none());
        // Heroic is first of all a way to play Epic's games.
        let heroic = family_of(families(), "flathub:com.heroicgameslauncher.hgl").map(|f| f.name.as_str());
        assert_eq!(heroic, Some("Epic Games"));
        // And is offered for GOG and Amazon too.
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let sources = [SourceKind::Winget, SourceKind::Web, SourceKind::Flathub, SourceKind::Aur];
        let gog: Vec<&str> = family_named(families(), "gog galaxy")
            .unwrap()
            .here(&sources, &linux)
            .iter()
            .map(|m| m.label.as_str())
            .collect();
        assert_eq!(&gog[..3], ["GOG Galaxy app", "Heroic Games Launcher", "Heroic Games Launcher"], "{gog:?}");
        assert!(gog.contains(&"Minigalaxy") && gog.contains(&"Lutris"));
    }

    #[test]
    fn a_game_blocked_on_linux_is_offered_there_the_way_that_works() {
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let windows = Platform::preset("windows-x64").unwrap();
        let sources =
            [SourceKind::Winget, SourceKind::Web, SourceKind::Flathub, SourceKind::Aur, SourceKind::GooglePlay];
        let ids = |name: &str, platform: &Platform| -> Vec<String> {
            let family = family_named(families(), name).unwrap();
            family.here(&sources, platform).iter().map(|m| m.id.clone()).collect()
        };
        // Roblox's Windows player is turned away on Linux; Sober runs its Android app.
        let roblox = ids("roblox", &linux);
        assert_eq!(roblox, ["flathub:org.vinegarhq.Sober", "winget:Roblox.Roblox"]);
        // Riot's games are for Windows only, one installer per region.
        assert!(ids("league of legends", &linux).is_empty() && ids("valorant", &linux).is_empty());
        assert_eq!(ids("league of legends", &windows).len(), 11);
        assert_eq!(ids("valorant", &windows)[0], "winget:RiotGames.Valorant.NA");
    }

    #[test]
    fn a_launcher_that_is_only_made_for_windows_is_still_the_way_to_use_its_service_on_linux() {
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let sources = [SourceKind::Winget, SourceKind::Web, SourceKind::Flathub, SourceKind::Aur];
        let ids = |name: &str| -> Vec<String> {
            let family = family_named(families(), name).unwrap();
            family.here(&sources, &linux).iter().map(|m| m.id.clone()).collect()
        };
        // Battle.net is Blizzard's launcher, run through Proton: not its website, and
        // not another launcher that installs it.
        let battle = ids("battle.net");
        assert_eq!(battle[0], "winget:Blizzard.BattleNet", "{battle:?}");
        assert_eq!(battle[1], "web:battle.net");
        // A Windows program that is not the way to use its service still goes last.
        let spotify = ids("spotify");
        assert_eq!(spotify.last().map(String::as_str), Some("winget:Spotify.Spotify"), "{spotify:?}");
        assert_eq!(ids("github").first().map(String::as_str), Some("web:github.com"));
        // And the home page's Battle.net is that launcher on Linux, as on Windows.
        let listed = crate::essentials::all().iter().find(|app| app.name == "Battle.net").unwrap();
        assert_eq!(listed.here(&sources, &linux).unwrap().id.to_string(), "winget:Blizzard.BattleNet");
    }

    #[test]
    fn what_is_made_for_this_system_comes_before_a_windows_program_run_through_a_translation() {
        let epic = family_named(families(), "epic games").expect("the Epic Games family");
        let linux = Platform::preset("linux-x64-arch").unwrap();
        // A Linux computer that can run Windows programs has winget's catalog too.
        let sources = [SourceKind::Recipe, SourceKind::Winget, SourceKind::Flathub, SourceKind::Aur];
        let here: Vec<&str> = epic.here(&sources, &linux).iter().map(|m| m.id.as_str()).collect();
        // Epic's own Linux launcher, from Epic's website, first; then the same launcher
        // as others package it, ahead of the other launchers for Epic's games.
        assert_eq!(here[..2], ["recipe:epic-games-launcher", "flathub:com.epicgames.launcher"], "{here:?}");
        assert_eq!(here.last(), Some(&"winget:EpicGames.EpicGamesLauncher"), "its Windows program is there, last");
        assert!(here.contains(&"aur:epic-games-launcher-bin") && here.contains(&"aur:rare"));
        // Volunteers' packages of it are not Epic's, and say so.
        let flathub = epic.members.iter().find(|m| m.id == "flathub:com.epicgames.launcher").unwrap();
        assert_eq!(flathub.describe(), "Epic Games Launcher  ·  Flathub  ·  unofficial");
        // Without the makers' websites (switched off), Epic's launcher still leads, as Flathub has it.
        let without = [SourceKind::Winget, SourceKind::Flathub, SourceKind::Aur];
        assert_eq!(epic.first_here(&without, &linux).unwrap().id, "flathub:com.epicgames.launcher");
        // On Windows it is simply the service's own app, first; a Linux recipe is not for it.
        let windows = Platform::preset("windows-x64").unwrap();
        let first = epic.first_here(&[SourceKind::Recipe, SourceKind::Winget], &windows).unwrap();
        assert_eq!(first.id, "winget:EpicGames.EpicGamesLauncher");
        // And the home page's "Epic Games" is, on Linux, Epic's Linux launcher; on
        // Windows, Epic's Windows one.
        let listed = crate::essentials::all().iter().find(|app| app.name == "Epic Games").unwrap();
        let on_linux = listed.here(&sources, &linux).unwrap();
        assert_eq!(
            (on_linux.id.to_string().as_str(), on_linux.name.as_str()),
            ("recipe:epic-games-launcher", "Epic Games Launcher")
        );
        let on_windows = listed.here(&[SourceKind::Winget], &windows).unwrap();
        assert_eq!(
            (on_windows.id.to_string().as_str(), on_windows.name.as_str()),
            ("winget:EpicGames.EpicGamesLauncher", "Epic Games")
        );
        // Without anything made for Linux to offer, the Windows program is what there is.
        let only = listed.here(&[SourceKind::Winget], &linux).unwrap();
        assert_eq!(only.id.to_string(), "winget:EpicGames.EpicGamesLauncher");
    }

    #[test]
    fn on_a_tv_the_services_own_tv_app_leads_then_its_website_then_the_rest() {
        let list = families();
        let tv = Platform::preset("linux-tv").unwrap();
        let sources = [SourceKind::Web, SourceKind::Flathub, SourceKind::GitHub];
        let order = |family: &str, platform: &Platform| -> Vec<&str> {
            let mut labels: Vec<&str> =
                family_named(list, family).unwrap().here(&sources, platform).iter().map(|m| m.label.as_str()).collect();
            labels.dedup();
            labels
        };
        assert_eq!(order("plex", &tv), ["Plex HTPC", "Plex website", "Plex for desktop", "Plexamp"]);
        // No TV app of YouTube's own: its website stays ahead of the apps others made.
        assert_eq!(order("youtube", &tv), ["YouTube website", "VacuumTube", "FreeTube"]);
        // On a computer the service's own apps for one lead, then its website, then
        // its app for a TV.
        let desktop = Platform::preset("linux-x64-debian").unwrap();
        assert_eq!(order("plex", &desktop), ["Plex for desktop", "Plexamp", "Plex website", "Plex HTPC"]);
        assert_eq!(order("youtube", &desktop), ["YouTube website", "VacuumTube", "FreeTube"]);
        let first = family_named(list, "plex").unwrap().first_here(&sources, &tv).unwrap();
        assert_eq!(first.id, "flathub:tv.plex.PlexHTPC");
    }

    #[test]
    fn a_family_offers_only_what_this_device_can_use() {
        let list = families();
        let youtube = family_named(list, "youtube").unwrap();
        let on = |preset: &str, sources: &[SourceKind]| -> Vec<&str> {
            let platform = Platform::preset(preset).unwrap();
            youtube.here(sources, &platform).iter().map(|m| m.id.as_str()).collect()
        };
        let windows = on("windows-x64", &[SourceKind::GitHub, SourceKind::Winget]);
        assert_eq!(windows, ["github:shy1132/VacuumTube", "github:FreeTubeApp/FreeTube"], "no Android apps on Windows");
        let linux_tv = on("linux-tv", &[SourceKind::Web, SourceKind::Flathub, SourceKind::GitHub]);
        assert_eq!(linux_tv[0], "web:youtube.com", "the service's own site comes first where it can be used");
        assert!(
            linux_tv.contains(&"flathub:rocks.shy.VacuumTube")
                && !linux_tv.iter().any(|id| id.contains("SmartTube") || id.contains("NewPipe"))
        );
        // A phone gets the phone app, not the one made for Android TVs.
        let phone = on("android-arm64", &[SourceKind::GitHub, SourceKind::FDroid]);
        assert_eq!(phone, ["fdroid:org.schabi.newpipe", "github:TeamNewPipe/NewPipe"]);
        assert_eq!(youtube.members[1].describe(), "VacuumTube  ·  Flathub  ·  unofficial");
    }

    #[test]
    fn a_broken_or_hostile_list_is_harmless() {
        assert!(parse("not json").is_empty());
        let odd = r#"{"families":[{"name":"X","members":[{"id":"github:../etc","label":"bad"},{"id":"nonsense","label":"bad"}]},
                                  {"name":"","members":[{"id":"github:a/b","label":"ok"}]}]}"#;
        assert!(parse(odd).is_empty(), "ids that could not be opened are dropped, and so are empty families");
    }
}
