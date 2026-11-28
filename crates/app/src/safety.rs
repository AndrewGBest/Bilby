//! Showing what each source does to keep the person safe: on an app's page, beside
//! the other sources of the same app, in Settings, and once before the first install
//! from a source where nobody checks what is published.

use crate::gate::Guarded;
use crate::text::l;
use crate::{App, AppWindow, SafetyFact, SourceSafety, Store};
use bilby_core::model::{AppId, SourceKind};
use bilby_core::safety::{self, Fact, Mark};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub(crate) fn rows(facts: &[Fact]) -> ModelRc<SafetyFact> {
    let rows: Vec<SafetyFact> = facts
        .iter()
        .map(|fact| SafetyFact {
            mark: match fact.mark {
                Mark::Good => 0,
                Mark::Note => 1,
                Mark::Risk => 2,
            },
            text: l(&fact.text),
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

/// The five things said of a source, under its name.
pub(crate) fn of_source(kind: SourceKind, id: &str, system: &str) -> SourceSafety {
    SourceSafety { id: id.into(), label: l(kind.label()), facts: rows(&safety::of_source(kind, system)) }
}

impl App {
    /// The facts for the app on the page and the file its button installs.
    pub(crate) fn show_safety(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let facts = {
            let current = self.current.lock().unwrap();
            let Some(details) = current.details.as_ref() else { return };
            let option = current.release().and_then(|release| release.options.first());
            let own = self.safety_own.lock().unwrap().clone();
            safety::of_app(&details.summary, option, own, &self.platform.read().unwrap().os_name)
        };
        store.set_safety(rows(&facts));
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

    /// Before the first install from a source where nobody checks what is published:
    /// say what is different about it, once. True when the question was put and the
    /// install waits for the answer.
    pub(crate) fn warns_before_first_install(&self, ui: &AppWindow, index: i32) -> bool {
        let (kind, installed) = {
            let current = self.current.lock().unwrap();
            let Some(details) = current.details.as_ref() else { return false };
            let id = &details.summary.id;
            (id.source, self.state.lock().unwrap().installed(&id.to_string()).is_some())
        };
        // An update of something already here is not a first install.
        let known = self.state().settings.warned_sources.iter().any(|name| name == kind.prefix());
        let Some((title, text)) = safety::before_first_install(kind).filter(|_| !installed && !known) else {
            return false;
        };
        self.ask(ui, 1, &title, &text, Guarded::FirstFrom(index, kind.prefix().to_string()));
        let store = ui.global::<Store>();
        store.set_gate_no(l("Cancel"));
        store.set_gate_yes(l("Install it"));
        true
    }
}
