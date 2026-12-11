//! "These are the same app": the person says two listings are one, and Crumpet Store files
//! that for them with its makers (see `crumpet_fetch::report`).

use crate::{App, AppWindow, SameRow, Store};
use crumpet_fetch::model::AppId;
use crumpet_fetch::report::{Listing, Same};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::sync::Arc;

/// Where the panel stands, as the page reads it.
pub(crate) const PICKING: i32 = 0;
pub(crate) const ASKING: i32 = 1;
pub(crate) const SENDING: i32 = 2;
pub(crate) const SENT: i32 = 3;

impl App {
    /// A page was opened: nothing is left of what was being said on the last one.
    pub(crate) fn clear_same(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        store.set_same_open(false);
        store.set_same_state(PICKING);
        store.set_same_searching(false);
        store.set_same_found(ModelRc::new(VecModel::<SameRow>::default()));
        store.set_same_picked(SameRow::default());
    }

    /// Look for the other listing by its name.
    pub fn same_search(self: &Arc<Self>, ui: &AppWindow, words: &str) {
        let store = ui.global::<Store>();
        let words = words.trim().to_string();
        store.set_same_picked(SameRow::default());
        store.set_same_state(PICKING);
        if words.is_empty() {
            store.set_same_found(ModelRc::new(VecModel::<SameRow>::default()));
            return;
        }
        let this = store.get_app().id.to_string();
        store.set_same_searching(true);
        // The words last asked about: an answer to earlier ones, arriving later, is dropped.
        *self.same_asked.lock().unwrap() = words.clone();
        let asked = words.clone();
        self.job(
            move |app| Ok(app.catalog().search(&asked).apps),
            move |app, ui, found: crumpet_fetch::Result<Vec<crumpet_fetch::model::AppSummary>>| {
                let store = ui.global::<Store>();
                // The page was left while it looked, or other words were typed since:
                // only the answer to what is in the box now is shown.
                if store.get_app().id != this.as_str() || *app.same_asked.lock().unwrap() != words {
                    return;
                }
                let here = AppId::parse(&this);
                let rows: Vec<SameRow> = found
                    .unwrap_or_default()
                    .iter()
                    // Not this listing, and none Crumpet Store already shows with it.
                    .filter(|app| {
                        here.as_ref()
                            .is_some_and(|here| *here != app.id && !crumpet_fetch::merge::known_same(here, &app.id))
                    })
                    .take(6)
                    .map(|app| SameRow {
                        id: app.id.to_string().into(),
                        name: app.name.as_str().into(),
                        source: app.id.source.label().into(),
                        summary: app.summary.as_str().into(),
                    })
                    .collect();
                store.set_same_searching(false);
                store.set_same_found(ModelRc::new(VecModel::from(rows)));
            },
        );
    }

    /// The person chose the other listing.
    pub fn same_pick(&self, ui: &AppWindow, id: &str) {
        let store = ui.global::<Store>();
        let picked = store.get_same_found().iter().find(|row| row.id == id).unwrap_or_default();
        store.set_same_picked(picked);
        store.set_same_state(PICKING);
    }

    fn same_pair(&self, ui: &AppWindow) -> Option<Same> {
        let store = ui.global::<Store>();
        let (app, picked) = (store.get_app(), store.get_same_picked());
        let one = AppId::parse(app.id.as_str())?;
        let other = AppId::parse(picked.id.as_str())?;
        Some(Same {
            one: Listing { source: one.source.label().to_string(), id: one, name: app.name.to_string() },
            other: Listing { source: other.source.label().to_string(), id: other, name: picked.name.to_string() },
        })
    }

    /// Send what the person said. Where their GitHub sign-in may not write in their
    /// name yet, they are asked for that first, once, and it is sent when they agree.
    pub fn same_send(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let Some(pair) = self.same_pair(ui) else { return };
        if let Some(problem) = pair.problem() {
            self.toast(ui, problem, false);
            return;
        }
        let settings = self.state().settings;
        if settings.reported_same.contains(&pair.key()) {
            store.set_same_state(SENT);
            self.toast(ui, "You have already sent this. Thank you.", false);
            return;
        }
        let token = self.state().sign_ins.github_token.trim().to_string();
        if token.is_empty() || !settings.github_writes {
            store.set_same_state(ASKING);
            return;
        }
        store.set_same_state(SENDING);
        let this = store.get_app().id.to_string();
        let key = pair.key();
        self.job(
            move |app| pair.file(app.catalog().http().as_ref(), &token),
            move |app, ui, filed| {
                let store = ui.global::<Store>();
                let still_here = store.get_app().id == this.as_str();
                match filed {
                    Ok(_) => {
                        app.update_state(ui, |state| state.settings.reported_same.push(key));
                        if still_here {
                            store.set_same_state(SENT);
                        }
                        app.toast(ui, "Sent to Crumpet Store's makers under your GitHub name. Thank you.", false);
                    }
                    // GitHub no longer lets this sign-in write: ask again.
                    Err(e) if crumpet_fetch::report::needs_permission(&e) => {
                        app.update_state(ui, |state| state.settings.github_writes = false);
                        if still_here {
                            store.set_same_state(ASKING);
                        }
                    }
                    Err(e) => {
                        if still_here {
                            store.set_same_state(PICKING);
                        }
                        app.toast(ui, &format!("It could not be sent: {e}"), true);
                    }
                }
            },
        );
    }

    /// The person agreed to be asked by GitHub: sign in there with the one
    /// permission that sending takes. What they were sending goes when it is given.
    pub fn same_allow(self: &Arc<Self>, ui: &AppWindow) {
        self.github_signin_for(ui, true);
    }
}
