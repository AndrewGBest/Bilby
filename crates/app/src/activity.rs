//! Everything the store is doing, in one list: what is being installed, what waits
//! its turn, the system's update, the downloads still arriving, and how the last
//! few installs ended. Shown at the top of the Library, with what is under way
//! in a corner of every page, so that work started on one page is not lost from
//! view on the next.

use crate::cards::SYSTEM_CARD;
use crate::text::l;
use crate::{ActivityRow, App, AppWindow, Store};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

/// How an install ended: whose it was, and what was said of it.
#[derive(Debug, Clone)]
pub(crate) struct Ended {
    pub id: String,
    pub name: String,
    pub said: String,
    pub failed: bool,
}

/// How many endings are kept: the last few of this sitting.
const KEPT: usize = 8;

/// The install under way has moved on: say so in its row, which is the first
/// (see [`App::show_activity`]). Called from where its progress arrives, which
/// has the window but not the store's own state.
pub(crate) fn tick(ui: &AppWindow) {
    let store = ui.global::<Store>();
    let rows = store.get_activity();
    let Some(mut row) = rows.row_data(0).filter(|row| row.state == 0 && row.id != SYSTEM_CARD) else {
        return;
    };
    let progress = store.get_install_progress();
    row.progress = progress;
    if store.get_install_step().is_empty() && progress > 0.01 {
        row.status = l(format!("Downloading…  {}%", (progress * 100.0).round() as u32));
    }
    rows.set_row_data(0, row);
}

impl App {
    /// Keep how an install ended, newest first, for the Activity list.
    pub(crate) fn note_ended(&self, id: &str, name: &str, said: &str, failed: bool) {
        let mut ended = self.ended.lock().unwrap();
        ended.retain(|earlier| !earlier.id.eq_ignore_ascii_case(id));
        ended.push_front(Ended { id: id.to_string(), name: name.to_string(), said: said.to_string(), failed });
        ended.truncate(KEPT);
    }

    /// Forget how earlier installs ended. What is under way stays.
    pub fn clear_activity(&self, ui: &AppWindow) {
        self.ended.lock().unwrap().clear();
        self.show_activity(ui);
    }

    /// Put the list together from what the store knows right now.
    pub(crate) fn show_activity(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let mut rows: Vec<ActivityRow> = Vec::new();
        // The install under way: one at a time.
        if let Some((id, name)) = self.installing.lock().unwrap().clone() {
            let progress = store.get_install_progress();
            let step = store.get_install_step();
            let status = if !step.is_empty() {
                step
            } else if progress > 0.01 {
                l(format!("Downloading…  {}%", (progress * 100.0).round() as u32))
            } else {
                l("Starting…")
            };
            rows.push(ActivityRow { id: id.into(), name: name.into(), status, progress, state: 0 });
        }
        // The system's own update.
        if store.get_system_state() == 4 {
            let step = store.get_system_step();
            rows.push(ActivityRow {
                id: SYSTEM_CARD.into(),
                name: store.get_system_name(),
                status: if step.is_empty() { l("Installing updates…") } else { step },
                progress: store.get_system_progress(),
                state: 0,
            });
        }
        // Torrents still arriving.
        for download in store.get_downloads().iter().filter(|download| download.place.is_empty()) {
            rows.push(ActivityRow {
                id: download.id,
                name: download.name,
                status: download.status,
                progress: download.progress,
                state: 0,
            });
        }
        // What waits its turn behind the install under way.
        for waiting in self.download_queue.lock().unwrap().iter() {
            rows.push(ActivityRow {
                id: waiting.details.summary.id.to_string().into(),
                name: waiting.name.as_str().into(),
                status: l("Waiting its turn"),
                progress: -1.0,
                state: 1,
            });
        }
        let under_way = rows.len() as i32;
        // And how the last few ended.
        for ended in self.ended.lock().unwrap().iter() {
            // (Not one that has since been started again.)
            if rows.iter().any(|row| row.id.as_str().eq_ignore_ascii_case(&ended.id)) {
                continue;
            }
            rows.push(ActivityRow {
                id: ended.id.as_str().into(),
                name: ended.name.as_str().into(),
                status: l(ended.said.as_str()),
                progress: -1.0,
                state: if ended.failed { 3 } else { 2 },
            });
        }
        store.set_activity_install(self.installing.lock().unwrap().is_some());
        store.set_activity_running(under_way);
        store.set_activity(ModelRc::new(VecModel::from(rows)));
    }
}
