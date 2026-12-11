//! Showing what each source does to keep the person safe: on an app's page, beside
//! the other sources of the same app, in Settings, and once before the first install
//! from a source where nobody checks what is published.

use crate::gate::Guarded;
use crate::text::l;
use crate::{App, AppWindow, Brief, SafetyFact, SafetyPermission, SourceSafety, Store};
use crumpet_fetch::advice;
use crumpet_fetch::model::{AppId, AppSummary, SourceKind};
use crumpet_fetch::safety::{self, About, Fact, Mark};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::sync::atomic::Ordering;
use std::sync::Arc;

fn mark(mark: Mark) -> i32 {
    match mark {
        Mark::Good => 0,
        Mark::Note => 1,
        Mark::Risk => 2,
    }
}

pub(crate) fn rows(facts: &[Fact]) -> ModelRc<SafetyFact> {
    let rows: Vec<SafetyFact> = facts
        .iter()
        .map(|fact| SafetyFact {
            mark: mark(fact.mark),
            about: match fact.about {
                About::Review => 0,
                About::Build => 1,
                About::Download => 2,
                About::Access => 3,
                About::Updates => 4,
                About::Publisher => 5,
                About::Other => 6,
            },
            text: l(&fact.text),
            permissions: ModelRc::new(VecModel::from(
                fact.permissions
                    .iter()
                    .map(|asked| SafetyPermission {
                        mark: mark(asked.mark),
                        about: l(asked.about),
                        text: l(&asked.text),
                    })
                    .collect::<Vec<_>>(),
            )),
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

/// How many of what is said are protections, things worth knowing, and risks:
/// every fact, and every permission under one.
pub(crate) fn tally(facts: &[Fact]) -> ModelRc<i32> {
    let mut counts = [0; 3];
    for said in
        facts.iter().map(|fact| fact.mark).chain(facts.iter().flat_map(|fact| fact.permissions.iter().map(|p| p.mark)))
    {
        counts[mark(said) as usize] += 1;
    }
    ModelRc::new(VecModel::from(counts.to_vec()))
}

/// The five things said of a source, under its name.
pub(crate) fn of_source(kind: SourceKind, id: &str, system: &str) -> SourceSafety {
    let facts = safety::of_source(kind, system);
    SourceSafety { id: id.into(), label: l(kind.label()), facts: rows(&facts), tally: tally(&facts) }
}

impl App {
    /// The facts for the app on the page and the file its button installs; and for
    /// each other file offered, the lines that would be different for that one.
    pub(crate) fn show_safety(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let system = self.platform.read().unwrap().os_name.clone();
        let (facts, others) = {
            let current = self.current.lock().unwrap();
            let Some(details) = current.details.as_ref() else { return };
            let options = current.release().map(|release| release.options.as_slice()).unwrap_or_default();
            let own = self.safety_own.lock().unwrap().clone();
            let facts = safety::of_app(&details.summary, options.first(), own.clone(), &system);
            let others: Vec<Vec<Fact>> = options
                .iter()
                .skip(1)
                .map(|option| {
                    safety::of_app(&details.summary, Some(option), own.clone(), &system)
                        .into_iter()
                        .filter(|fact| !facts.contains(fact))
                        .collect()
                })
                .collect();
            (facts, others)
        };
        store.set_safety(rows(&facts));
        store.set_safety_tally(tally(&facts));
        // The same in a few words each, for the line that stands for them.
        if let Some(kind) = AppId::parse(store.get_app().id.as_str()).map(|id| id.source) {
            let said: Vec<Brief> = advice::verdict(&facts, kind, &system)
                .into_iter()
                .map(|brief| Brief { mark: mark(brief.mark), text: l(&brief.text) })
                .collect();
            store.set_verdict(ModelRc::new(VecModel::from(said)));
        }
        self.show_source_notes(&store, &facts);
        let shown = store.get_options();
        for (at, different) in others.iter().enumerate() {
            if let Some(mut row) = shown.row_data(at + 1) {
                row.safety = rows(different);
                shown.set_row_data(at + 1, row);
            }
        }
    }

    /// Ask the source what it says of this one app (the files a Flatpak asks to
    /// reach). Extra: without an answer the page keeps what holds for the source.
    pub(crate) fn load_safety(self: &Arc<Self>, id: AppId, generation: u64) {
        self.job(
            move |app| app.catalog().safety(&id),
            move |app, ui, own| {
                if app.details_generation.load(Ordering::SeqCst) == generation && !own.is_empty() {
                    *app.safety_own.lock().unwrap() = own;
                    app.show_safety(ui);
                }
            },
        );
    }

    /// The same five things for each other source the open app can come from, to
    /// set beside the one chosen.
    pub(crate) fn show_source_comparison(&self, store: &Store) {
        let system = self.platform.read().unwrap().os_name.clone();
        let others: Vec<SourceSafety> = store
            .get_app_sources()
            .iter()
            .filter(|source| !source.on)
            .filter_map(|source| Some(of_source(AppId::parse(&source.id)?.source, &source.id, &system)))
            .collect();
        store.set_other_sources(ModelRc::new(VecModel::from(others)));
    }

    /// How each other source of the open app differs from the one on the page, in
    /// one line: "Flathub: sandboxed, reviewed". Only what differs is said.
    fn show_source_notes(&self, store: &Store, chosen: &[Fact]) {
        let system = self.platform.read().unwrap().os_name.clone();
        let versions = self.alternate_versions.lock().unwrap();
        let entry = |id: &str| -> Option<AppSummary> {
            let mut app = AppSummary::new(AppId::parse(id)?, "");
            app.version = versions.get(id).cloned();
            Some(app)
        };
        let Some(mut here) = entry(store.get_app().id.as_str()) else { return };
        // The page knows the version it shows better than the search did.
        let shown = store.get_app().version.to_string();
        if !shown.is_empty() {
            here.version = Some(shown);
        }
        let notes: Vec<String> = store
            .get_app_sources()
            .iter()
            .filter(|source| !source.on)
            .filter_map(|source| {
                let other = entry(source.id.as_str())?;
                let theirs = safety::of_source(other.id.source, &system);
                let differs: Vec<String> =
                    advice::differs(chosen, &here, &theirs, &other).iter().map(|what| crate::i18n::tr(what)).collect();
                (!differs.is_empty()).then(|| format!("{}: {}", source.label, differs.join(", ")))
            })
            .collect();
        // And, on the source the search showed first, why it was that one.
        let why = self.lead_why.lock().unwrap().get(store.get_app().id.as_str()).cloned();
        let why = why.filter(|_| store.get_app_sources().iter().any(|source| !source.on));
        let mut said: Vec<String> = why.iter().map(|why| crate::i18n::tr(why)).collect();
        if !notes.is_empty() {
            said.push(notes.join("   ·   "));
        }
        store.set_source_notes(said.join("\n").into());
    }

    /// Before the first install from a source where nobody checks what is published:
    /// say what is different about it, once. True when the question was put and the
    /// install waits for the answer.
    pub(crate) fn warns_before_first_install(&self, ui: &AppWindow, index: i32) -> bool {
        let (kind, installed, verb) = {
            let current = self.current.lock().unwrap();
            let Some(details) = current.details.as_ref() else { return false };
            let id = &details.summary.id;
            // A torrent the maker offers is only downloaded: nothing of it runs, so
            // there is nothing here to be warned of. (A torrent from anywhere is
            // another matter, and has its own notice.)
            let only_fetched = current
                .release()
                .and_then(|release| release.options.get(index.max(0) as usize))
                .is_some_and(|option| option.info.format == crumpet_fetch::asset::Format::Torrent);
            if only_fetched && id.source != crumpet_fetch::model::SourceKind::Torrent {
                return false;
            }
            // A program a torrent brought is asked about every time, not once:
            // nobody has checked it, and it is about to be let loose.
            let from_torrent = id.source == crumpet_fetch::model::SourceKind::Torrent && !only_fetched;
            if from_torrent {
                if self.answered(&self.program_confirmed, &id.to_string()) {
                    return false;
                }
                let name = current
                    .release()
                    .and_then(|release| release.options.get(index.max(0) as usize))
                    .map(|option| option.asset.name.clone())
                    .unwrap_or_default();
                drop(current);
                let text = format!(
                    "{name} came from a torrent. Nobody has checked it, and once installed it can do whatever you can. Install it only if you trust where the torrent came from."
                );
                self.ask(
                    ui,
                    1,
                    "Install a program from a torrent?",
                    &text,
                    Guarded::FirstFrom(index, FROM_TORRENT.to_string()),
                );
                let store = ui.global::<Store>();
                store.set_gate_no(l("Cancel"));
                store.set_gate_yes(l("Install"));
                return true;
            }
            // The word on the button that was pressed: "Install", "Download".
            let verb = current
                .release()
                .and_then(|release| release.options.get(index.max(0) as usize))
                .map(|option| option.plan.verb.clone())
                .unwrap_or_else(|| "Install".to_string());
            // Already here, through the store or not: this is an update of it.
            let here = self.state.lock().unwrap().installed(&id.to_string()).is_some()
                || self
                    .elsewhere
                    .read()
                    .unwrap()
                    .apps
                    .iter()
                    .any(|(known, _)| known.eq_ignore_ascii_case(&id.to_string()));
            (id.source, here, verb)
        };
        // An update of something already here is not a first install.
        let known = self.state().settings.warned_sources.iter().any(|name| name == kind.prefix());
        let Some((title, text)) = safety::before_first_install(kind).filter(|_| !installed && !known) else {
            return false;
        };
        self.ask(ui, 1, &title, &text, Guarded::FirstFrom(index, kind.prefix().to_string()));
        let store = ui.global::<Store>();
        store.set_gate_no(l("Cancel"));
        store.set_gate_yes(l(&verb));
        true
    }
}

/// Stands in for a source's name in the question asked before a program from a
/// torrent is installed: that one is asked every time, and never remembered.
pub(crate) const FROM_TORRENT: &str = "a program from a torrent"; // (not shown)

impl App {
    /// Open an address for the person: in Crumpet Browser on a TV, where that is the
    /// browser a remote can work, and in their usual browser anywhere else.
    pub fn open_address(&self, ui: &AppWindow, url: &str) {
        // A player's review on Steam opens in the Steam app where that is installed:
        // the person is signed in there. Failing that, in the browser like the rest.
        if !self.lacks_steam() && !self.opens_sites_in_browser() {
            if let Some(inside) = crumpet_fetch::source::steam::in_steam(url) {
                if (self.opener)(std::path::Path::new(&inside)).is_ok() {
                    return;
                }
            }
        }
        let browser = self
            .opens_sites_in_browser()
            .then(|| crumpet_fetch_install::install::find_tv_browser(&self.dirs))
            .flatten();
        let opened = match browser {
            // The same rule as for the browser (`install::open_url`): an address from a
            // listing is anyone's to write, and only an https one is opened.
            Some(_) if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c.is_control()) => {
                Err(crumpet_fetch::Error::Unsupported(format!("Refusing to open \"{url}\": not an https link")))
            }
            Some(browser) => (self.runner)(&browser.program, &browser.args(&[format!("--url={url}")])),
            None => (self.browser)(url),
        };
        if let Err(e) = opened {
            self.toast(ui, &e.to_string(), true);
        }
    }
}
