//! What an app's page says at a glance, so that nobody has to read a table to
//! decide: the few words of its security details, whether anyone still looks after
//! it, what kind of licence it has, and how another source of it differs.
//!
//! Everything here is worked out from what the store already knows of the app.
//! Each line is the short form of something the page says in full one step below.

use crate::model::{age_label, AppSummary, SourceKind};
use crate::safety::{About, Fact, Mark};

/// A few words of an app's security details, with how they read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief {
    pub mark: Mark,
    pub text: String,
}

/// Whether a fact about what an app can reach says it is held in a sandbox:
/// `None` where it says neither (a website, something only downloaded).
pub fn sandboxed(fact: &Fact) -> Option<bool> {
    if fact.about != About::Access {
        return None;
    }
    if fact.text.starts_with("Sandboxed") {
        Some(true)
    } else if fact.text.starts_with("Not sandboxed") {
        Some(false)
    } else {
        None
    }
}

/// The security details in a few words each, most telling first: who reviews it,
/// whether its publisher is confirmed, whether it is sandboxed, whether the
/// download is checked. A risk is said; something merely worth knowing is left
/// for the details, so that the line is short and amber means something.
pub fn verdict(facts: &[Fact], kind: SourceKind, system: &str) -> Vec<Brief> {
    let reviewer = match kind {
        SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper => system,
        other => other.label(),
    };
    let mut said = Vec::new();
    let mut say = |mark: Mark, text: String| said.push(Brief { mark, text });
    for about in [About::Review, About::Publisher, About::Access, About::Download] {
        let Some(fact) = facts.iter().find(|fact| fact.about == about) else { continue };
        match (about, fact.mark) {
            (About::Review, Mark::Good) => say(Mark::Good, format!("Reviewed by {reviewer}")),
            (About::Review, Mark::Risk) => say(Mark::Risk, "Not reviewed".to_string()),
            (About::Publisher, Mark::Good) => say(Mark::Good, "Publisher confirmed".to_string()),
            (About::Access, mark) => match sandboxed(fact) {
                Some(true) => say(mark, "Sandboxed".to_string()),
                Some(false) => say(mark, "Not sandboxed".to_string()),
                None => {}
            },
            (About::Download, Mark::Good) => say(Mark::Good, "Download checked".to_string()),
            _ => {}
        }
    }
    said
}

/// Whether the security details start out open on an app's page. They do where
/// the facts are the point: a torrent, a build script from the AUR, a maker's
/// website, a list the person added. Everywhere else the short line stands for
/// them until it is pressed.
pub fn details_start_open(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::Torrent | SourceKind::Aur | SourceKind::Recipe | SourceKind::Own)
}

/// Whether anyone still looks after an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// New versions keep coming.
    Active,
    /// Nothing new for a good while.
    Quiet,
    /// Its makers or its source say it is over, or nothing has come for years.
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthLine {
    pub state: Health,
    pub text: String,
}

// The words a source's own warning is known by.
const CLOSED: [&str; 3] = ["archived", "no longer maintained", "end of its life"]; // (not shown)
const DEPRECATED: [&str; 2] = ["deprecated", "disabled"]; // (not shown)
const ORPHANED: [&str; 2] = ["orphan", "no maintainer"]; // (not shown)
const BEHIND: [&str; 2] = ["out of date", "out-of-date"]; // (not shown)

/// One line on whether an app is still looked after, from what its source says of
/// it (`warning`) and the days its versions came out (`dates`, newest first, as
/// `YYYY-MM-DD`). `None` where that is no question to ask: a game in a shop is
/// finished, not abandoned, and a torrent or a website was never "maintained".
pub fn health(kind: SourceKind, warning: Option<&str>, dates: &[String], now_unix: u64) -> Option<HealthLine> {
    use SourceKind as S;
    if matches!(kind, S::Torrent | S::Gog | S::Steam | S::MicrosoftStore | S::MacAppStore | S::GooglePlay | S::Web) {
        return None;
    }
    let line = |state: Health, text: String| Some(HealthLine { state, text });
    // What the source says outright comes before anything worked out from dates.
    let small = warning.unwrap_or("").to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| small.contains(word));
    if says(&CLOSED) {
        return line(Health::Ended, "No longer maintained: its makers have closed it.".to_string());
    }
    if says(&DEPRECATED) {
        return line(Health::Ended, format!("No longer maintained: {} marks it as deprecated.", kind.label()));
    }
    if says(&ORPHANED) {
        return line(Health::Ended, "Its package has no maintainer right now.".to_string());
    }
    if says(&BEHIND) {
        return line(Health::Quiet, "Its package is behind the app's newest version.".to_string());
    }
    let days_ago = |date: &String| crate::model::days_since(date, now_unix);
    let newest = dates.first()?;
    let days = days_ago(newest)?;
    let age = age_label(newest, now_unix);
    if days > 730 {
        return line(Health::Ended, format!("No new version in {} years. It may no longer be maintained.", days / 365));
    }
    if days > 365 {
        return line(Health::Quiet, format!("Quiet: the last new version was {age}."));
    }
    // How often versions come, from the last few: the days between the newest and
    // the oldest of them, shared out.
    let recent: Vec<i64> = dates.iter().take(8).filter_map(days_ago).collect();
    let pace = match (recent.first(), recent.last()) {
        (Some(first), Some(last)) if recent.len() >= 3 && last > first => (last - first) / (recent.len() as i64 - 1),
        _ => 0,
    };
    let text = match pace {
        0 => format!("Actively maintained: new version {age}."),
        1..=10 => format!("Actively maintained: new version {age}, about one a week."),
        11..=45 => format!("Actively maintained: new version {age}, about one a month."),
        46..=150 => format!("Actively maintained: new version {age}, one every few months."),
        _ => format!("Actively maintained: new version {age}, about one a year."),
    };
    line(Health::Active, text)
}

/// How a work nobody holds rights in is said, in words.
const UNOWNED: &str = "public domain"; // (not shown)

/// How well something made for another system runs on this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runs {
    Well,
    /// With problems, or nobody has said.
    Partly,
    Badly,
}

/// The answer to "will it run here?" for a game made for another system, taken
/// out of what its source says of it: how well, the sentences that say so, and what
/// is left of the source's words without that line. `None` where the source says
/// nothing of the kind (a game made for this system, an app).
pub fn runs_here(warning: &str) -> Option<(Runs, Vec<String>, String)> {
    use crate::source::steam::{PROTON, REPORTED};
    let (at, said) = PROTON.iter().enumerate().find(|(_, said)| warning.contains(**said))?;
    let runs = match at {
        0 | 1 => Runs::Well,
        2 | 5 => Runs::Partly,
        _ => Runs::Badly,
    };
    let mut rest = warning.replacen(said, "", 1);
    let mut line = vec![said.to_string()];
    // How many players that rests on, where it is said, stays with it.
    if let Some(end) = rest.find(REPORTED) {
        let start = rest[..end].rfind(|c: char| !c.is_ascii_digit()).map(|at| at + 1).unwrap_or(0);
        if start < end {
            line.push(format!("{}{REPORTED}", &rest[start..end]));
            rest.replace_range(start..end + REPORTED.len(), "");
        }
    }
    Some((runs, line, rest.split_whitespace().collect::<Vec<_>>().join(" ")))
}

/// The answer to "will it run here?" for a game, from everyone who has a word on it,
/// in the order their word counts:
///
/// 1. Valve, which tested the game on SteamOS (`steam::VALVE`). Where Valve has tested
///    it, its verdict decides, even against the list of games blocked by anti-cheat: a
///    test beats a list kept by hand, which is behind as often as Valve is.
/// 2. Otherwise a game whose anti-cheat keeps it from Linux (`anticheat`), by the
///    word of AreWeAntiCheatYet.
/// 3. Then what players report at ProtonDB (`runs_here`), which adds to either of the
///    above and decides alone where neither has a word.
///
/// How well, the sentences that say so, and what is left of the source's other words.
pub fn runs_line(warning: &str, blocked: Option<&crate::anticheat::Blocked>) -> Option<(Runs, Vec<String>, String)> {
    use crate::source::steam::VALVE;
    let valve = VALVE.iter().enumerate().find(|(_, said)| warning.contains(**said));
    let rest = match valve {
        Some((_, said)) => warning.replacen(said, "", 1).split_whitespace().collect::<Vec<_>>().join(" "),
        None => warning.to_string(),
    };
    let players = runs_here(&rest);
    let (players_runs, players_line, rest) = match players {
        Some((runs, line, rest)) => (Some(runs), line, rest),
        None => (None, Vec::new(), rest),
    };
    let (runs, mut line) = match (valve, blocked) {
        (Some((at, said)), _) => (if at == 0 { Runs::Well } else { Runs::Badly }, vec![said.to_string()]),
        (None, Some(blocked)) => (Runs::Badly, blocked.sentences()),
        (None, None) => (players_runs?, Vec::new()),
    };
    line.extend(players_line);
    Some((runs, line, rest))
}

/// A licence's kind in two words, for everyone who does not know licences by
/// name: "Open source" or "Proprietary". Empty where the name does not say.
pub fn licence_kind(licence: &str) -> &'static str {
    let small = licence.trim().to_lowercase();
    if small.is_empty() {
        return "";
    }
    let closed = ["proprietary", "commercial", "freeware", "unfree", "all rights reserved", "eula"]; // (not shown)
    if closed.iter().any(|word| small.contains(word)) {
        return "Proprietary";
    }
    // The licences nearly all open-source software uses, by how their names begin.
    let open = [
        "gpl",
        "lgpl",
        "agpl",
        "mit",
        "apache",
        "bsd",
        "mpl",
        "isc",
        "zlib",
        "unlicense",
        "cc0",
        "epl",
        "artistic", // (not shown)
        "bsl-1",
        "boost",
        "wtfpl",
        "eupl",
        "cddl",
        "ofl",
        "psf",
        "python",
        "0bsd",
        "cc-by",
        "gfdl",
        "postgresql", // (not shown)
        "openssl",
        "public-domain",
        "libpng",
        "ncsa",
        "upl",
        "x11",
        "mulanpsl",
        "vim",
        "ruby", // (not shown)
    ];
    // A name counts when the licence begins with it and no letter follows ("MIT",
    // "MIT-0", "GPL-3.0", not a word that merely starts the same way).
    let named = |part: &str| {
        let part = part.strip_prefix("gnu ").unwrap_or(part); // (not shown)
        open.iter().any(|name| {
            part.strip_prefix(name).is_some_and(|rest| !rest.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
        })
    };
    // "MIT OR Apache-2.0", "GPL-2.0-only AND LGPL-2.1+", "(MIT)": every part named.
    let parts: Vec<&str> = small
        .split(['(', ')', ',', '/'])
        .flat_map(|piece| piece.split(" or "))
        .flat_map(|piece| piece.split(" and "))
        .flat_map(|piece| piece.split(" with "))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if !parts.is_empty() && (named(parts[0]) || parts[0].starts_with(UNOWNED)) {
        return "Open source";
    }
    ""
}

/// How another source of the same app differs from the one on the page, in a few
/// words each: what it does that the chosen one does not, and the other way round.
/// `chosen` are the page's own security details; `other` the other source's.
pub fn differs(chosen: &[Fact], chosen_app: &AppSummary, other: &[Fact], other_app: &AppSummary) -> Vec<String> {
    let mark_of = |facts: &[Fact], about: About| facts.iter().find(|fact| fact.about == about).map(|fact| fact.mark);
    let held = |facts: &[Fact]| facts.iter().find_map(sandboxed);
    let mut said = Vec::new();
    match (mark_of(chosen, About::Review), mark_of(other, About::Review)) {
        (Some(mine), Some(Mark::Good)) if mine != Mark::Good => said.push("reviewed".to_string()),
        (Some(Mark::Good), Some(Mark::Risk)) => said.push("not reviewed".to_string()),
        _ => {}
    }
    match (held(chosen), held(other)) {
        (Some(false), Some(true)) => said.push("sandboxed".to_string()),
        (Some(true), Some(false)) => said.push("not sandboxed".to_string()),
        _ => {}
    }
    if let (Some(mine), Some(theirs)) = (chosen_app.version.as_deref(), other_app.version.as_deref()) {
        if crate::version::is_newer(theirs, mine) {
            said.push(format!("newer version ({theirs})"));
        } else if crate::version::is_newer(mine, theirs) {
            said.push(format!("older version ({theirs})"));
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valve_has_the_first_word_on_a_game_then_the_anticheat_list_then_players() {
        use crate::anticheat::{Block, Blocked};
        use crate::source::steam::{PROTON, VALVE};
        let listed = Blocked {
            game: "Apex Legends".into(),
            block: Block::Denied,
            anticheats: vec!["Easy Anti-Cheat".into()],
            page: None,
        };
        let players = format!("{} 1795 players reported on it at ProtonDB.", PROTON[2]);
        // Valve tested it and found its anti-cheat refuses Linux: Valve says it, once.
        let (runs, line, _) = runs_line(&format!("{} {players}", VALVE[1]), Some(&listed)).unwrap();
        assert_eq!((runs, line[0].as_str()), (Runs::Badly, VALVE[1]));
        assert!(!line.iter().any(|said| said.contains("AreWeAntiCheatYet")), "{line:?}");
        assert!(line.contains(&PROTON[2].to_string()), "players' word stays: {line:?}");
        // Valve found it works, though the list says it is blocked: the test wins.
        let (runs, line, _) = runs_line(&format!("{} {players}", VALVE[0]), Some(&listed)).unwrap();
        assert_eq!((runs, line[0].as_str()), (Runs::Well, VALVE[0]));
        // Valve has not tested it: the list decides, players' word after it.
        let (runs, line, _) = runs_line(&players, Some(&listed)).unwrap();
        assert_eq!(runs, Runs::Badly);
        assert!(line[0].starts_with("AreWeAntiCheatYet reports") && line.contains(&PROTON[2].to_string()));
        // Nobody but players: as before; nobody at all: nothing.
        assert_eq!(runs_line(&players, None).unwrap().0, Runs::Partly);
        assert!(runs_line("Steam is not installed on this device.", None).is_none());
        // What is not about running stays where it was.
        let (_, _, rest) = runs_line(&format!("{} Steam says it also needs: EA Account.", VALVE[2]), None).unwrap();
        assert_eq!(rest, "Steam says it also needs: EA Account.");
    }
    use crate::model::AppId;
    use crate::safety::of_source;

    const NOW: u64 = 1_795_000_000; // 2026-11-18

    fn briefs(kind: SourceKind) -> Vec<String> {
        verdict(&of_source(kind, "Arch Linux"), kind, "Arch Linux").into_iter().map(|brief| brief.text).collect()
    }

    #[test]
    fn the_security_details_are_said_in_a_few_words() {
        assert_eq!(briefs(SourceKind::Flathub), ["Reviewed by Flathub", "Sandboxed", "Download checked"]);
        assert_eq!(briefs(SourceKind::Pacman), ["Reviewed by Arch Linux", "Not sandboxed", "Download checked"]);
        assert_eq!(briefs(SourceKind::GitHub), ["Not reviewed", "Not sandboxed"]);
        assert_eq!(briefs(SourceKind::Web), Vec::<String>::new());
        // What is only worth knowing is not amber: a system package is not held in
        // a sandbox, like every other program on the system.
        let marks = |kind| -> Vec<Mark> {
            verdict(&of_source(kind, "Arch Linux"), kind, "Arch Linux").into_iter().map(|b| b.mark).collect()
        };
        assert_eq!(marks(SourceKind::Pacman), [Mark::Good, Mark::Note, Mark::Good]);
        assert_eq!(marks(SourceKind::GitHub), [Mark::Risk, Mark::Risk]);
    }

    #[test]
    fn every_source_says_whether_it_is_sandboxed_or_is_known_not_to() {
        use SourceKind as S;
        for kind in [S::GitHub, S::Flathub, S::Aur, S::Pacman, S::Apt, S::Homebrew, S::Winget, S::FDroid, S::Steam] {
            let facts = of_source(kind, "Arch Linux");
            assert!(facts.iter().any(|fact| sandboxed(fact).is_some()), "{kind:?} says neither");
        }
    }

    #[test]
    fn the_details_start_open_only_where_the_facts_are_the_point() {
        assert!(details_start_open(SourceKind::Torrent) && details_start_open(SourceKind::Aur));
        assert!(!details_start_open(SourceKind::Flathub) && !details_start_open(SourceKind::Pacman));
    }

    fn dates(days_ago: &[u64]) -> Vec<String> {
        days_ago.iter().map(|days| crate::model::date_from_unix((NOW - days * 86_400) as i64)).collect()
    }

    #[test]
    fn health_is_one_line_in_three_states() {
        let said = |kind, warning: Option<&str>, days: &[u64]| {
            health(kind, warning, &dates(days), NOW).map(|line| (line.state, line.text))
        };
        assert_eq!(
            said(SourceKind::GitHub, None, &[11, 40, 72, 101]),
            Some((Health::Active, "Actively maintained: new version 11 days ago, about one a month.".to_string()))
        );
        assert_eq!(
            said(SourceKind::GitHub, None, &[3]),
            Some((Health::Active, "Actively maintained: new version 3 days ago.".to_string()))
        );
        assert_eq!(
            said(SourceKind::Flathub, None, &[420, 800]),
            Some((Health::Quiet, "Quiet: the last new version was 14 months ago.".to_string()))
        );
        assert_eq!(
            said(SourceKind::GitHub, None, &[1200]).map(|(state, _)| state),
            Some(Health::Ended),
            "years without a version"
        );
        assert_eq!(
            said(SourceKind::GitHub, Some("This project is archived."), &[5]).map(|(state, _)| state),
            Some(Health::Ended),
            "what its makers say comes before a recent date"
        );
        assert_eq!(
            said(SourceKind::Aur, Some("Flagged out of date"), &[5]).map(|(state, _)| state),
            Some(Health::Quiet)
        );
        // Not a question for a shop's game, a torrent, or something with no dates.
        assert_eq!(said(SourceKind::Steam, None, &[3000]), None);
        assert_eq!(said(SourceKind::Torrent, None, &[3000]), None);
        assert_eq!(said(SourceKind::GitHub, None, &[]), None);
    }

    #[test]
    fn a_licence_is_open_source_or_proprietary_where_its_name_says() {
        for open in
            ["GPL-3.0-or-later", "MIT", "Apache-2.0", "MIT OR Apache-2.0", "BSD-3-Clause", "(MPL-2.0)", "GNU GPL 3"]
        {
            assert_eq!(licence_kind(open), "Open source", "{open}");
        }
        for closed in ["LicenseRef-proprietary=https://example.com/terms", "Proprietary", "Freeware"] {
            assert_eq!(licence_kind(closed), "Proprietary", "{closed}");
        }
        for unknown in ["", "custom", "LicenseRef-something", "Mitsubishi"] {
            assert_eq!(licence_kind(unknown), "", "{unknown}");
        }
    }

    #[test]
    fn whether_a_game_runs_here_is_taken_out_of_what_its_shop_says() {
        use crate::source::steam::PROTON;
        let said =
            format!("Steam is not installed on this device. {} 812 players reported on it at ProtonDB.", PROTON[1]);
        let (runs, line, rest) = runs_here(&said).unwrap();
        assert_eq!(runs, Runs::Well);
        assert_eq!(line, [PROTON[1].to_string(), "812 players reported on it at ProtonDB.".to_string()]);
        assert_eq!(rest, "Steam is not installed on this device.");
        assert_eq!(runs_here(PROTON[4]).map(|(runs, _, rest)| (runs, rest)), Some((Runs::Badly, String::new())));
        assert_eq!(runs_here(PROTON[5]).map(|(runs, _, _)| runs), Some(Runs::Partly));
        assert_eq!(runs_here("Not released yet."), None);
    }

    #[test]
    fn another_source_says_only_what_is_different_about_it() {
        let app = |id: &str, version: &str| {
            let mut app = AppSummary::new(AppId::parse(id).unwrap(), "Harbor");
            app.version = Some(version.to_string());
            app
        };
        let (github, flathub) =
            (of_source(SourceKind::GitHub, "Arch Linux"), of_source(SourceKind::Flathub, "Arch Linux"));
        let (here, there) = (app("github:harbor/harbor", "2.1.0"), app("flathub:org.harbor.Harbor", "2.0.0"));
        assert_eq!(differs(&github, &here, &flathub, &there), ["reviewed", "sandboxed", "older version (2.0.0)"]);
        assert_eq!(
            differs(&flathub, &there, &github, &here),
            ["not reviewed", "not sandboxed", "newer version (2.1.0)"]
        );
        assert!(differs(&github, &here, &github, &here).is_empty());
    }
}
