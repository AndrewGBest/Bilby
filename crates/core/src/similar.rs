//! Other apps that do the same job as the one on a page.
//!
//! The same app from another source is a choice of source, made beside the button.
//! These are different apps: what someone weighing this one might pick instead.
//! They come from three places, the surest first:
//!
//! 1. the hand-kept groups of apps of a kind (see `alike`), which are a person's
//!    judgement;
//! 2. what the app's own source files under the same tags: Flathub's categories
//!    and keywords, a GitHub project's topics, the AUR's keywords, the Snap
//!    Store's categories, GOG's genres, Steam's own "more like this". An app from
//!    a system repository is looked up on Flathub by the name desktops know it by;
//! 3. failing both, a search for what the app and its tags say, kept only where
//!    the other app says much the same. That last is a guess and is labelled as one.
//!
//! What the sources file an app under also orders the list: the more of its tags
//! another app's own words share, the higher it stands.
//!
//! A code host is asked sparingly: one search, and a look at each of a few
//! projects to see that it has a file for this device, and none of that once the
//! requests GitHub allows are running low.

use crate::catalog::Catalog;
use crate::model::{AppId, AppSummary, SourceKind};

/// What was found, and how sure it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Similar {
    /// What they have in common, where that is known: "Video players".
    pub group: String,
    /// Found by what the app says of itself, not by anyone's filing: a guess.
    pub guessed: bool,
    pub apps: Vec<AppSummary>,
}

/// Words that say nothing about what an app is for.
const PLAIN: [&str; 50] = [
    "the",
    "and",
    "for",
    "with",
    "your",
    "you",
    "that",
    "this",
    "from",
    "any",
    "all",
    "are",
    "can",
    "app",
    "apps", // (not shown)
    "application",
    "tool",
    "tools",
    "simple",
    "easy",
    "fast",
    "free",
    "open",
    "source",
    "written",
    "based",
    "using", // (not shown)
    "use",
    "into",
    "over",
    "more",
    "most",
    "best",
    "new",
    "other",
    "its",
    "one",
    "linux",
    "windows",
    "android", // (not shown)
    "desktop",
    "client",
    "made",
    "modern",
    "cli",
    "command",
    "line",
    "gui",
    "library",
    "utility", // (not shown)
];

/// The words of a text that say what a thing is for, lower-cased, each once.
pub fn telling_words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase) {
        if word.chars().count() >= 3 && !PLAIN.contains(&word.as_str()) && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

fn games(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::Steam | SourceKind::Gog)
}

impl Catalog {
    /// Apps to weigh against `app`, best first. `also` are the same app's ids at
    /// its other sources, so that it is recognised by any of them and never listed
    /// against itself.
    pub fn similar(&self, app: &AppSummary, also: &[AppId], limit: usize) -> Similar {
        let mut found = Similar::default();
        // A torrent is whatever its maker named it: nothing is known of what it is.
        if app.id.source == SourceKind::Torrent {
            return found;
        }
        // The name desktops know it by, where a catalog on the device says: a system
        // package is then also what Flathub files under that name.
        let by_desktop_name = self
            .rated_id(&app.id)
            .map(|name| AppId::new(SourceKind::Flathub, name))
            .filter(|id| crate::model::valid_key(id.source, &id.key) && id.source != app.id.source);
        let ids: Vec<&AppId> = std::iter::once(&app.id).chain(also).chain(by_desktop_name.iter()).collect();
        let active = self.active_sources();
        // The same app under a packager's name for it ("kestrel-git", "kestrel-bin")
        // is a choice of source too, not another app.
        let bare = |name: &str| -> String {
            let small = name.trim().to_lowercase();
            let ends = ["-git", "-bin", "-appimage", "-nightly", "-beta", "-stable", "-dev", "-qt", "-gtk"]; // (not shown)
            ends.iter().find_map(|end| small.strip_suffix(end)).unwrap_or(&small).to_string()
        };
        let is_it = |other: &AppSummary| {
            ids.contains(&&other.id) || bare(&other.name) == bare(&app.name) || crate::merge::same_app(app, other)
        };
        let add = |list: &mut Vec<AppSummary>, other: AppSummary| {
            let seen = list.iter().any(|kept| kept.id == other.id || kept.name.eq_ignore_ascii_case(&other.name));
            if !seen && !is_it(&other) {
                list.push(other);
            }
        };

        // 1. A person's judgement: the group it is kept in.
        let group = crate::alike::groups().iter().find(|group| {
            group.members.iter().any(|member| {
                ids.iter().any(|id| member.is(id))
                    // By name, from a catalog the list has no id of this app for. Never
                    // a code host's project: anyone can name a repository anything.
                    || (!app.id.source.is_forge()
                        && member.name.eq_ignore_ascii_case(&app.name)
                        && !member.ids.iter().filter_map(|id| AppId::parse(id)).any(|id| id.source == app.id.source))
            })
        });
        if let Some(group) = group {
            found.group = group.name.clone();
            let listed: Vec<AppSummary> =
                group.members.iter().filter_map(|member| member.here(&active, &self.platform)).collect();
            // What each one's source says of it (its rating, price, licence), asked
            // all at once. A code host is not asked; what the list says stands.
            let told: Vec<AppSummary> = std::thread::scope(|scope| {
                let asked: Vec<_> = listed
                    .into_iter()
                    .map(|known| {
                        scope.spawn(move || {
                            if known.id.source.is_forge() {
                                return known;
                            }
                            match self.source_summary(&known.id) {
                                Ok(mut said) => {
                                    // The list's own name and words read better than a package's.
                                    said.name = known.name.clone();
                                    if !known.summary.is_empty() {
                                        said.summary = known.summary.clone();
                                    }
                                    said
                                }
                                Err(_) => known,
                            }
                        })
                    })
                    .collect();
                asked.into_iter().filter_map(|answer| answer.join().ok()).collect()
            });
            for other in told {
                add(&mut found.apps, other);
            }
        }

        // What its sources file it under, in their own words, asked all at once.
        let in_use = self.sources_in_use();
        let filed: Vec<(Vec<String>, Vec<AppSummary>)> = std::thread::scope(|scope| {
            let asked: Vec<_> = ids
                .iter()
                .filter_map(|id| Some((*id, *in_use.iter().find(|source| source.kind() == id.source)?)))
                .map(|(id, source)| {
                    let wanted = found.apps.len() < limit;
                    scope.spawn(move || {
                        let alike = if wanted { source.similar(&id.key, limit) } else { Vec::new() };
                        (source.tags(&id.key), alike)
                    })
                })
                .collect();
            asked.into_iter().filter_map(|answer| answer.join().ok()).collect()
        });
        let tags: Vec<String> = filed.iter().flat_map(|(tags, _)| tags.clone()).collect();
        let words = {
            let kinds: Vec<&str> =
                app.categories.iter().filter_map(|key| crate::categories::by_key(key)).map(|c| c.title).collect();
            telling_words(&format!("{} {} {}", kinds.join(" "), tags.join(" "), app.summary))
        };
        let shared = |other: &AppSummary| {
            let theirs = telling_words(&format!("{} {}", other.name, other.summary));
            words.iter().filter(|word| theirs.contains(word)).count()
        };

        // 2. What its sources file under the same tags: those whose own words share
        // the most with this app's first, otherwise in the source's order.
        let mut alike: Vec<AppSummary> = filed.into_iter().flat_map(|(_, alike)| alike).collect();
        alike.sort_by_key(|other| std::cmp::Reverse(shared(other)));
        // A code host's project is only offered once it is known to have a file
        // for this device: a few are looked at, while requests are not running low.
        // (The allowance last heard of may be the small one for searches or the
        // larger one for everything else: half of either left is plenty.)
        let quota = self.quota();
        let plenty = quota.is_none_or(|quota| quota.remaining * 2 >= quota.limit);
        // Someone signed in has requests to spare for looking at more of them.
        let look_at = if quota.is_some_and(|quota| quota.limit >= 1000) { 8 } else { 4 };
        // Where enough of them say something this app says too, the ones that share
        // nothing with it are left out: a broad category holds a lot besides.
        if alike.iter().filter(|other| shared(other) > 0).count() >= 3 {
            alike.retain(|other| shared(other) > 0);
        }
        let mut looked_at = 0;
        for other in alike {
            if found.apps.len() >= limit {
                break;
            }
            if !other.id.source.is_forge() {
                add(&mut found.apps, other);
                continue;
            }
            if !plenty || looked_at >= look_at || is_it(&other) {
                continue;
            }
            looked_at += 1;
            let Some(source) = in_use.iter().find(|source| source.kind() == other.id.source) else { continue };
            if let Ok(Some(runs)) = self.check_here(source.as_ref(), other) {
                if runs.install_label.as_deref() != Some(crate::catalog::NOT_HERE) {
                    add(&mut found.apps, runs);
                }
            }
        }

        // 3. A guess from what it and its tags say, where nothing surer was found.
        if found.apps.is_empty() && words.len() >= 2 && app.id.source != SourceKind::Web {
            // Asked by its tags first, which are what sources file things under,
            // then by its own first words.
            let mut queries: Vec<String> = Vec::new();
            let tagged = telling_words(&tags.join(" "));
            if tagged.len() >= 2 {
                queries.push(tagged[..2].join(" "));
            }
            queries.push(telling_words(&app.summary).iter().take(2).cloned().collect::<Vec<_>>().join(" "));
            queries.retain(|query| query.contains(' '));
            queries.dedup();
            let asked: Vec<_> = in_use
                .iter()
                .filter(|source| {
                    let kind = source.kind();
                    source.available_on(&self.platform)
                        && !kind.is_forge()
                        && !matches!(kind, SourceKind::Torrent | SourceKind::Web | SourceKind::Own)
                        && games(kind) == games(app.id.source)
                })
                .collect();
            let hits: Vec<AppSummary> = std::thread::scope(|scope| {
                let mut answers = Vec::new();
                for source in &asked {
                    for query in &queries {
                        answers.push(scope.spawn(move || source.search(query, limit * 2).unwrap_or_default()));
                    }
                }
                answers.into_iter().flat_map(|answer| answer.join().unwrap_or_default()).collect()
            });
            // Kept only where the other app says much the same of itself.
            let mut close: Vec<(usize, AppSummary)> =
                hits.into_iter().map(|other| (shared(&other), other)).filter(|(shared, _)| *shared >= 2).collect();
            close.sort_by_key(|(shared, other)| (std::cmp::Reverse(*shared), std::cmp::Reverse(other.popularity)));
            for (_, other) in close {
                add(&mut found.apps, other);
            }
            found.guessed = !found.apps.is_empty();
        }

        // As on the home page: adult things only where asked for, and never what is
        // not recommended at all.
        if self.parental.family_mode || !self.parental.adult_on_home {
            found.apps.retain(|other| !other.adult);
        }
        found.apps.retain(|other| !other.restricted && !self.parental.too_old(other));
        found.apps.truncate(limit);
        for other in &mut found.apps {
            other.rating = other.rating.or_else(|| self.rating_for(&other.id));
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Platform;

    #[test]
    fn the_words_that_say_what_an_app_is_for() {
        assert_eq!(
            telling_words("A friendly prompt for any shell, written in Rust."),
            ["friendly", "prompt", "shell", "rust"]
        );
        assert!(telling_words("The app for you").is_empty());
    }

    #[test]
    fn an_apps_source_says_what_else_is_of_its_kind() {
        let catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
        let quillpad = catalog.source_summary(&AppId::parse("flathub:io.quillpad.Quillpad").unwrap()).unwrap();
        let found = catalog.similar(&quillpad, &[], 6);
        let names: Vec<&str> = found.apps.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Sundial"], "the other made-up app Flathub files as an office tool");
        assert!(!found.guessed);
    }

    #[test]
    fn a_guess_is_made_from_what_an_app_says_and_is_called_one() {
        let catalog = Catalog::demo(Platform::preset("linux-x64-arch").unwrap());
        // A project on a code host that no list and no category knows: a made-up
        // one whose words are those of a Flathub app.
        let mut app = AppSummary::new(AppId::parse("github:someone/jotter").unwrap(), "Jotter");
        app.summary = "Notes and lists for your computer.".to_string();
        let found = catalog.similar(&app, &[], 6);
        assert_eq!(found.apps.iter().map(|app| app.name.as_str()).collect::<Vec<_>>(), ["Quillpad"]);
        assert!(found.guessed);
        // Its own package under a packager's name is the same app, not a similar one.
        let mut kestrel = AppSummary::new(AppId::parse("github:kestrel-sh/kestrel").unwrap(), "Kestrel");
        kestrel.summary = "A friendly prompt for any shell, written in Rust.".to_string();
        let names: Vec<String> = catalog.similar(&kestrel, &[], 6).apps.into_iter().map(|app| app.name).collect();
        assert!(!names.iter().any(|name| name.starts_with("kestrel")), "{names:?}");
        // Nothing alike: nothing is shown, not the nearest thing there happens to be.
        app.summary = "Tunes violins by ear.".to_string();
        assert!(catalog.similar(&app, &[], 6).apps.is_empty());
        // And nothing is ever said of a torrent.
        let torrent = AppSummary::new(AppId::parse(&format!("torrent:{}", "a".repeat(40))).unwrap(), "Quillpad");
        assert!(catalog.similar(&torrent, &[], 6).apps.is_empty());
    }
}
