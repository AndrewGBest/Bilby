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

    /// What is worth knowing of the open app, most important first
    /// (`Store.glance-all`), and the three of them its page sets beside its main
    /// button (`Store.glance`), from what the page already says at length: whether it
    /// runs here, how well it suits the device, the security details in brief,
    /// what it needs first and what is in the way. Each is a few words and one
    /// short line that fits beside the button, with the whole of it kept for the
    /// list of them all. What is in the way and what to know first are never
    /// crowded out by what is good.
    pub fn show_glance(&self, store: &Store) {
        let tr = crate::i18n::tr;
        // A sentence of the page's own: "What: the rest" is split at the colon; a
        // short one is its own title; a long one is told in full in the list.
        let split = |text: &str| -> (String, String) {
            let text = text.trim();
            match text.split_once(": ") {
                Some((what, rest)) if what.chars().count() <= 24 => {
                    let mut letters = rest.chars();
                    let rest: String =
                        letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default();
                    (what.to_string(), rest)
                }
                // Its own title, with where the word comes from under it; or too long
                // for one: then the sentence itself is the line, as far as it goes.
                _ if text.chars().count() <= 26 => (text.trim_end_matches('.').to_string(), tr("Its source says so")),
                // A source's own sentence: its first few words stand for it, cut at
                // a word. ("Worth knowing" over every such sentence said nothing.)
                _ => {
                    let mut title = String::new();
                    for word in text.split_whitespace() {
                        if !title.is_empty() && title.chars().count() + word.chars().count() + 1 > 22 {
                            break;
                        }
                        if !title.is_empty() {
                            title.push(' ');
                        }
                        title.push_str(word);
                    }
                    let whole = title.chars().count() == text.chars().count();
                    let title = title.trim_end_matches([',', ';', ':', '.']).to_string();
                    (if whole { title } else { format!("{title}…") }, text.to_string())
                }
            }
        };
        // What the store itself warns of has a name of its own: its sentences are
        // known here, so each is told by what it is about. Found by the sentence as
        // the person reads it, whole or by its first part.
        let own = |warning: &str| -> Option<(String, String)> {
            // (Each is found by its words up to whatever is filled in: a version, say.)
            const OWN: [(&str, &str, &str); 3] = [
                (
                    "Websites open in Crumpet Browser, a browser for TVs. It is not on this TV yet, so Crumpet Store installs it along with this.",
                    "Needs Crumpet Browser",
                    "Installed along with this",
                ),
                ("This is a pre-release. It may be unfinished or unstable.", "Pre-release version", "It may be unfinished"),
                (
                    "This is an older version. The newest for this device is {newest}.",
                    "An older version",
                    "A newer one is for this device",
                ),
            ];
            OWN.iter()
                .find(|(whole, _, _)| {
                    let said = crate::i18n::tr_sentences(whole);
                    let fixed = said.split('{').next().unwrap_or_default();
                    !fixed.is_empty() && warning.starts_with(fixed)
                })
                .map(|(_, title, line)| (tr(title), tr(line)))
        };
        // The line under a title is short enough to be read whole beside the button:
        // a longer one is cut at a word, and told whole in the list. Never empty:
        // a title alone ("Made for Windows") left the person to
        // guess what was meant.
        let brief = |note: &str| -> String {
            let note = note.trim();
            if note.chars().count() <= 36 {
                return note.to_string();
            }
            let mut cut = String::new();
            for word in note.split_whitespace() {
                if cut.chars().count() + word.chars().count() + 1 > 33 {
                    break;
                }
                if !cut.is_empty() {
                    cut.push(' ');
                }
                cut.push_str(word);
            }
            format!("{}…", cut.trim_end_matches([',', ';', ':', '.']))
        };
        // (mark, place among the good ones, title, the short line, the whole of it)
        let mut said: Vec<(i32, i32, String, String, String)> = Vec::new();
        if store.get_details_loading() {
            store.set_glance(ModelRc::default());
            store.set_glance_all(ModelRc::default());
            return;
        }
        let installed = store.get_installed_version().to_string();
        if !installed.is_empty() {
            let version = if installed == "installed" { tr("On this device") } else { installed };
            said.push((0, 0, tr("Installed"), version, String::new()));
        }
        // The page could not be asked for afresh: what is shown is what was kept.
        if !store.get_details_error().is_empty() {
            said.push((2, -1, tr("Not up to date"), tr("Its source did not answer"), store.get_details_error().into()));
        }
        // The last install of it stopped short.
        if store.get_install_state() == 3 {
            said.push((3, -2, tr("The install stopped"), tr("It did not finish"), store.get_install_message().into()));
        }
        let runs = store.get_runs().to_string();
        if !runs.is_empty() {
            let (mark, kind) = match store.get_runs_state() {
                1 => (0, "Runs well here"),
                3 => (3, "Will not run here"),
                _ => (2, "May not run here"),
            };
            said.push((mark, 1, tr(kind), store.get_runs_brief().into(), runs));
        }
        // How well it suits the device in hand. (Violet for what works with a
        // reservation: blue is the main button's. Not said of what will not run:
        // how well it would suit the device is then beside the point.)
        let fit = if store.get_runs_state() == 3 { 0 } else { store.get_app().fit };
        let torrent = store.get_app().id.starts_with("torrent:"); // (not shown)
        let controls = store.get_app().controls.to_string();
        match fit {
            1 => said.push((
                0,
                2,
                tr("TV ready"),
                tr("Made for a remote"),
                tr("Made for a remote control and a big screen. Everything works from the sofa."),
            )),
            2 => said.push((
                4,
                2,
                tr("TV workable"),
                tr("A gamepad or remote works"),
                tr("Usable with a remote control or a gamepad, but not made for it: expect some small text or awkward menus."),
            )),
            3 => said.push((
                2,
                2,
                tr("Made for a desk"),
                tr("Needs a mouse and keyboard"),
                tr("Made for a desk. It needs a mouse and a keyboard to be of use."),
            )),
            4 => said.push((
                2,
                2,
                tr("Made for phones"),
                tr("Needs a touch screen"),
                tr("Made for a touch screen held in the hand."),
            )),
            _ => {}
        }
        // (With how it suits the device said, how it is driven is told in the list.)
        if !controls.is_empty() {
            let title = controls.trim_end_matches('.').to_string();
            said.push((0, if fit == 0 { 2 } else { 20 }, title, tr("It can be driven from the sofa"), String::new()));
        }
        // The security details in brief, as its source words them: who looked at
        // it, whether it is kept apart, whether the download is checked. Each with
        // the few words that say what that means.
        for (n, said_of) in store.get_verdict().iter().enumerate() {
            let text = said_of.text.to_string();
            let note = if text == tr("Not reviewed") && torrent {
                "Anyone can publish a torrent"
            } else if text == tr("Not reviewed") {
                "Nobody has vetted it"
            } else if text == tr("Sandboxed") {
                "Kept apart from your files"
            } else if text == tr("Not sandboxed") {
                "It can read your files"
            } else if text == tr("Download checked") {
                "Matches its published sum"
            } else if text == tr("Publisher confirmed") {
                "Its maker is who it says"
            } else if said_of.mark == 0 {
                "It checks what it lists"
            } else {
                ""
            };
            said.push((said_of.mark, 3 + n as i32, text, tr(note), String::new()));
        }
        // What is true of every torrent: who can see the download, and how what
        // arrives is checked. (That nobody reviewed it is its source's own word,
        // among the security details above.)
        if torrent {
            said.push((
                2,
                4,
                tr("Shared in public"),
                tr("Others see your address"),
                tr("While it comes down and is shared, the others sharing it can see this device's address on the internet."),
            ));
            said.push((
                0,
                5,
                tr("Checked as it arrives"),
                tr("Every piece is verified"),
                tr("Each piece is checked against the torrent's own sums as it arrives; one that does not match is thrown away and fetched again."),
            ));
        }
        let unavailable = store.get_unavailable().to_string();
        if !unavailable.is_empty() {
            said.push((3, 0, tr("Not available here"), brief(&unavailable), unavailable));
        }
        let mut needs = store.get_need_note().to_string();
        let helper = store.get_helper_label().to_string();
        let warned = store.get_warning().to_string();
        let mut warnings: Vec<&str> = warned.split('\n').filter(|line| !line.trim().is_empty()).collect();
        // What it needs first, and the page's word on why, are one thing to know.
        if !helper.is_empty() && needs.is_empty() && !warnings.is_empty() {
            needs = warnings.remove(0).to_string();
        }
        if !helper.is_empty() {
            // ("Install Steam" is the button; what is to be known is that it needs it.)
            let title = if helper == tr("Install Steam") {
                tr("Needs Steam")
            } else if helper == tr("Install Chromium") {
                tr("Needs Chromium")
            } else {
                tr("Needed first")
            };
            said.push((2, 0, title, tr("This installs it first"), needs));
        } else if !needs.is_empty() {
            said.push((2, 0, tr("Needed first"), tr("Added when it is installed"), needs));
        }
        // An add-on is of no use without what it is for.
        let base = store.get_add_on_to();
        if !base.id.is_empty() {
            let name = base.name.to_string();
            if base.installed {
                said.push((0, -1, tr("You have the game"), name, String::new()));
            } else {
                said.push((2, -1, tr("Needs {}").replace("{}", &name), tr("It is not on this device"), String::new()));
            }
        }
        for warning in warnings {
            let (title, note) = own(warning).unwrap_or_else(|| split(warning));
            said.push((2, 9, title, brief(&note), warning.to_string()));
        }
        let health = store.get_health().to_string();
        if !health.is_empty() {
            let (title, note) = split(&health);
            said.push((if store.get_health_state() == 3 { 2 } else { 1 }, 9, title, brief(&note), health));
        }
        if store.get_is_website() {
            said.push((1, 8, tr("Opens in Crumpet Browser"), tr("It is a website"), String::new()));
        }
        // Most important first, and shown in that order: what is in the way; then
        // everything to know first; then what is good or plain, by its place. A
        // warning is never dropped in favour of something good.
        let class = |mark: i32| match mark {
            3 => 0,
            2 => 1,
            _ => 2,
        };
        said.sort_by_key(|(mark, place, ..)| (class(*mark), *place));
        let all: Vec<crate::Check> = said
            .into_iter()
            .map(|(mark, _, title, note, more)| crate::Check {
                mark,
                title: title.into(),
                note: note.into(),
                more: more.into(),
            })
            .collect();
        let same = |a: &crate::Check, b: &crate::Check| a == b;
        let first: Vec<crate::Check> = all.iter().take(3).cloned().collect();
        if let Some(made) = crate::models::put_by(store.get_glance(), first, same) {
            store.set_glance(made);
        }
        if let Some(made) = crate::models::put_by(store.get_glance_all(), all, same) {
            store.set_glance_all(made);
        }
    }

    /// The open app's sources for the switch on its page (`Store.source-tabs` and
    /// the list of them all): the copy the person has first (installed, then owned),
    /// then the one Crumpet Store would pick, then the rest as they were found. Each
    /// says the one thing about it worth weighing against the others: what it
    /// costs, or which version it has; and, for the list, what sets it apart.
    pub(crate) fn show_source_tabs(&self, store: &Store) {
        let here = store.get_app().id.to_string();
        let sources: Vec<crate::SourceChoice> = store.get_app_sources().iter().collect();
        if sources.len() < 2 {
            store.set_source_tabs(ModelRc::default());
            store.set_source_list(ModelRc::default());
            store.set_source_more(0);
            store.set_source_pick(false);
            self.show_glance(store);
            return;
        }
        let system = self.platform.read().unwrap().os_name.clone();
        let versions = self.alternate_versions.lock().unwrap().clone();
        let kept = self.source_facts.lock().unwrap().clone();
        let picks = self.lead_why.lock().unwrap().clone();
        let entry = |id: &str| -> Option<AppSummary> {
            let mut app = AppSummary::new(AppId::parse(id)?, "");
            app.version = versions.get(id).cloned();
            Some(app)
        };
        let chosen_kind = AppId::parse(&here).map(|id| id.source);
        let chosen: Vec<Fact> = chosen_kind.map(|kind| safety::of_source(kind, &system)).unwrap_or_default();
        let mut chosen_app = entry(&here);
        let shown = store.get_app().version.to_string();
        if let (Some(app), false) = (chosen_app.as_mut(), shown.is_empty()) {
            app.version = Some(shown.clone());
        }
        // Why the search showed a source first, in the few words a list has room for.
        let short = |why: &str| -> &'static str {
            use crumpet_fetch::merge::{Why, RECOMMENDED};
            if why == RECOMMENDED {
                "Crumpet Store's pick for a system like this"
            } else if why == Why::Easier.sentence() {
                "Installs it for you, with nothing to set up"
            } else if why == Why::Native.sentence() {
                "Made for this system"
            } else {
                "The closest match, and the most used"
            }
        };
        let mut tabs: Vec<(u8, crate::SourceTab)> = sources
            .iter()
            .map(|source| {
                let id = source.id.to_string();
                let parsed = AppId::parse(&id);
                let kind = parsed.as_ref().map(|id| id.source);
                let installed = self.state.lock().unwrap().installed(&id).is_some();
                let owned = parsed.as_ref().is_some_and(|id| self.owns(id));
                let pick = picks.get(&id).map(|why| short(why));
                let (price, was) = kept.get(&id.to_lowercase()).cloned().unwrap_or_default();
                let version = if source.on && !shown.is_empty() {
                    shown.clone()
                } else {
                    versions.get(&id).cloned().unwrap_or_default()
                };
                // A price is what differs between shops; between places that give
                // it away, the version.
                let priced = matches!(kind, Some(SourceKind::Steam | SourceKind::Gog)) && !price.is_empty();
                let (fact, was) = if installed {
                    (crate::i18n::tr("Installed"), String::new())
                } else if owned {
                    (crate::i18n::tr("Yours"), String::new())
                } else if priced {
                    (price, was)
                } else if kind == Some(SourceKind::Web) {
                    // A website has no version ("web" was what stood here); its
                    // address is under its name already.
                    (String::new(), String::new())
                } else if !version.is_empty() {
                    (version, String::new())
                } else {
                    (price, was)
                };
                // What sets it apart: why it is first; else how it differs from the
                // one on the page; else what kind of place it is.
                let differs = match (&chosen_app, entry(&id), kind) {
                    (Some(mine), Some(other), Some(kind)) if !source.on => {
                        advice::differs(&chosen, mine, &safety::of_source(kind, &system), &other)
                    }
                    _ => Vec::new(),
                };
                let caution = differs.iter().any(|what| what.starts_with("not ") || what.starts_with("older"));
                let (why, mark) = match pick {
                    Some(why) => (crate::i18n::tr(why), 1),
                    None if !differs.is_empty() => {
                        let said: Vec<String> = differs.iter().map(|what| crate::i18n::tr(what)).collect();
                        let said = said.join(", ");
                        let mut letters = said.chars();
                        let said =
                            letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or(said);
                        (said, if caution { 2 } else { 0 })
                    }
                    None => (kind.map(|kind| crate::i18n::tr(kind.about())).unwrap_or_default(), 0),
                };
                let rank = if installed {
                    0
                } else if owned {
                    1
                } else if pick.is_some() {
                    2
                } else {
                    3
                };
                let tab = crate::SourceTab {
                    id: source.id.clone(),
                    label: source.label.clone(),
                    hue: kind.map(crate::cards::source_hue).unwrap_or(0),
                    fact: fact.into(),
                    was: was.into(),
                    on: source.on,
                    why: why.into(),
                    why_mark: mark,
                };
                (rank, tab)
            })
            .collect();
        tabs.sort_by_key(|(rank, _)| *rank);
        let all: Vec<crate::SourceTab> = tabs.into_iter().map(|(_, tab)| tab).collect();
        store.set_source_pick(all.iter().any(|tab| tab.on && tab.why_mark == 1));
        // The switch has room for four; the one the page is on is always among them.
        // Where their names run long (another language's, or a repository's own),
        // it shows three, then two, before any name is cut short: the rest are one
        // press away under "N more". Measured in letters, a little generously: what
        // each tab adds to its words is about seven letters' room.
        let room_for = |tabs: &[crate::SourceTab]| -> usize {
            tabs.iter()
                .map(|tab| {
                    let best = if tab.why_mark == 1 { 12 } else { 0 };
                    tab.label.chars().count() + tab.fact.chars().count() + tab.was.chars().count() + best + 7
                })
                .sum()
        };
        const LETTERS: usize = 78;
        let fitted = |room: usize| -> Vec<crate::SourceTab> {
            let mut shown: Vec<crate::SourceTab> = all.iter().take(room).cloned().collect();
            if let Some(on) = all.iter().position(|tab| tab.on).filter(|at| *at >= room) {
                shown[room - 1] = all[on].clone();
            }
            // With three or more, only the one shown says its fact: four prices or
            // versions in a row are no longer read, and would not fit.
            if all.len() > 2 {
                for tab in shown.iter_mut().filter(|tab| !tab.on) {
                    tab.fact = Default::default();
                    tab.was = Default::default();
                }
            }
            shown
        };
        let mut room = all.len().min(4);
        let mut shown_tabs = fitted(room);
        while room > 2 && room_for(&shown_tabs) > LETTERS {
            room -= 1;
            shown_tabs = fitted(room);
        }
        store.set_source_at(shown_tabs.iter().position(|tab| tab.on).unwrap_or(0) as i32);
        store.set_source_more(all.len().saturating_sub(room) as i32);
        store.set_source_tabs(ModelRc::new(VecModel::from(shown_tabs)));
        store.set_source_list(ModelRc::new(VecModel::from(all)));
        self.show_glance(store);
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
