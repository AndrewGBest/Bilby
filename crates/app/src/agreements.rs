//! The licence agreements an install accepts for the person, said before it does
//! (see `crumpet_fetch::agreements`): listed on the app's page, asked about before the
//! first install that accepts one, and listed in Settings once accepted.

use crate::gate::Guarded;
use crate::text::l;
use crate::{App, AppWindow, LinkRow, Store};
use crumpet_fetch::agreements::{self, Accepted, Agreement, How};
use crumpet_fetch::model::SourceKind;
use crumpet_fetch_install::install::Action;
use slint::{ComponentHandle, ModelRc, VecModel};

impl App {
    /// What installing option `index` of the open app accepts for the person: its own
    /// licence where winget or a quiet installer accepts it, and the licences of the
    /// pieces its run recipe puts in. `None` while the run recipe is still being read:
    /// nothing is installed before it is known.
    pub(crate) fn agreements_for(&self, index: i32) -> Option<Vec<Agreement>> {
        let current = self.current.lock().unwrap();
        let details = current.details.as_ref()?;
        let Some(option) = current.release().and_then(|r| r.options.get(index.max(0) as usize)) else {
            return Some(Vec::new());
        };
        let app = &details.summary;
        Some(match option.plan.action {
            Action::RunCommand if app.id.source == SourceKind::Winget => agreements::of_app(app, How::Winget),
            Action::WindowsApp => {
                let pieces = self.recipe_pieces.lock().unwrap();
                let (for_app, pieces) = pieces.as_ref()?;
                if *for_app != app.id.to_string() {
                    return None;
                }
                let mut all = agreements::of_app(app, How::QuietInstaller);
                all.extend(pieces.iter().map(|piece| agreements::of_winetricks(piece)));
                all
            }
            _ => Vec::new(),
        })
    }

    /// Put what installing the open app accepts on its page, where it can always be
    /// read.
    pub(crate) fn show_agreements(&self, ui: &AppWindow) {
        let rows: Vec<LinkRow> = self.agreements_for(0).unwrap_or_default().iter().map(link_row).collect();
        ui.global::<Store>().set_app_agreements(ModelRc::new(VecModel::from(rows)));
    }

    /// Put every agreement the person accepted in Settings, to read again.
    pub(crate) fn show_accepted(&self, ui: &AppWindow) {
        let rows: Vec<LinkRow> = self
            .state()
            .accepted
            .iter()
            .map(|done| LinkRow {
                label: l(format!("{}, accepted {}", done.agreement.name, done.on)),
                url: done.agreement.url.as_str().into(),
            })
            .collect();
        ui.global::<Store>().set_accepted_agreements(ModelRc::new(VecModel::from(rows)));
    }

    /// Before an install that accepts agreements the person has not accepted yet: the
    /// question, with each to read. True when it was asked (the install waits).
    pub(crate) fn asks_to_accept(&self, ui: &AppWindow, index: i32) -> bool {
        let Some(wanted) = self.agreements_for(index) else {
            self.toast(ui, "One moment: Crumpet Store is still finding out what this needs.", false);
            return true;
        };
        let accepted = self.state().shared.accepted;
        let owed: Vec<Agreement> = agreements::not_yet(&wanted, &accepted).into_iter().cloned().collect();
        if owed.is_empty() {
            return false;
        }
        let name = self.current.lock().unwrap().details.as_ref().map(|d| d.summary.name.clone()).unwrap_or_default();
        let text = format!(
            "Installing {} accepts these for you, without showing them on the way. Read them before you go on: they stay listed in Settings › Privacy.",
            name
        );
        self.ask(ui, 1, "Licences you accept", &text, Guarded::Accept(index, owed.clone()));
        let store = ui.global::<Store>();
        store.set_gate_links(ModelRc::new(VecModel::from(owed.iter().map(link_row).collect::<Vec<_>>())));
        store.set_gate_no(l("Cancel"));
        store.set_gate_yes(l("Accept and install"));
        true
    }

    /// The person accepted these: kept with the day, never asked again.
    pub(crate) fn accept(&self, ui: &AppWindow, owed: Vec<Agreement>) {
        let on = crumpet_fetch::model::date_from_unix(crate::state::now_unix() as i64);
        self.update_state(ui, move |state| {
            for agreement in owed {
                if !state.accepted.iter().any(|done| done.agreement.key == agreement.key) {
                    state.accepted.push(Accepted { agreement, on: on.clone() });
                }
            }
        });
        self.show_accepted(ui);
    }

    /// The keys of every agreement the person accepted, for an install to go by.
    pub(crate) fn accepted_keys(&self) -> Vec<String> {
        self.state().shared.accepted.into_iter().map(|done| done.agreement.key).collect()
    }
}

fn link_row(agreement: &Agreement) -> LinkRow {
    LinkRow { label: l(&agreement.name), url: agreement.url.as_str().into() }
}
