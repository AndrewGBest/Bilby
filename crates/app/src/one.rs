//! One piece of software, one card: a game sold at two stores is shown once on a
//! page, and its page offers both (see `crumpet_fetch::merge`, which keeps what
//! has been found to be the same thing).

use crate::{App, AppCard};
use crumpet_fetch::merge;
use crumpet_fetch::model::{AppId, AppSummary};
use std::collections::{HashMap, HashSet};

/// What a page already shows, so that the same thing from another source is not
/// shown beside it. Made for a page as it is put together, and asked about each
/// app in the order the page would show them: the first of a thing stays.
///
/// Told by what is cheap to tell for hundreds of apps at every redraw: the same id,
/// a source already known to be of the same thing, or the same game at the other
/// game store (its name without its edition). The slower comparing of names a
/// search does between catalogs is left to the search.
#[derive(Default)]
pub(crate) struct Shown {
    ids: HashSet<String>,
    games: HashMap<String, AppSummary>,
}

impl Shown {
    /// Is this the first of its kind on the page? Says no for one already shown
    /// from another source, and remembers the two as one thing, so that the card
    /// that stays says it has another source and its page offers it.
    pub(crate) fn first(&mut self, app: &AppSummary) -> bool {
        let id = app.id.to_string().to_lowercase();
        if !self.ids.insert(id.clone()) {
            return false;
        }
        let known = merge::sources_of(&id);
        if known
            .iter()
            .any(|member| !member.id.eq_ignore_ascii_case(&id) && self.ids.contains(&member.id.to_lowercase()))
        {
            return false;
        }
        if let Some(key) = merge::game_key(app) {
            match self.games.get(&key) {
                Some(shown) if shown.id.source != app.id.source => {
                    merge::remember([shown, app]);
                    return false;
                }
                // Two of one store's with one name are two things of that store's.
                Some(_) => {}
                None => {
                    self.games.insert(key, app.clone());
                }
            }
        }
        true
    }
}

/// Cards of a list, one per piece of software: the first of each stays.
pub(crate) fn once_each(cards: Vec<AppCard>) -> Vec<AppCard> {
    let mut shown = Shown::default();
    cards
        .into_iter()
        .filter(|card| match AppId::parse(card.id.as_str()) {
            Some(id) => shown.first(&AppSummary::new(id, card.name.to_string())),
            // A tile that is not an app (a button of the list's own).
            None => true,
        })
        .collect()
}

impl App {
    /// Every source the same software is known at, as `(id, what to call it)`; empty
    /// where there is only the one.
    pub(crate) fn sources_of(&self, id: &str) -> Vec<(String, String)> {
        let members = match AppId::parse(id) {
            Some(id) => self.catalog().sources_of(&id),
            None => merge::sources_of(id),
        };
        members.into_iter().map(|member| (member.id, member.label)).collect()
    }

    /// Which source of a thing its page opens on, when it was not asked for by
    /// source: the one that is installed, else one the person's account owns, else
    /// the one asked for. Somebody who has the game on GOG and presses its Steam
    /// card on the home page gets the page with their own copy's Play button, and
    /// the other store one press away.
    pub(crate) fn lead_of(&self, id: &str) -> String {
        let members = self.sources_of(id);
        let state = self.state.lock().unwrap();
        let installed = members.iter().find(|(member, _)| state.installed(member).is_some());
        drop(state);
        let owned = || members.iter().find(|(member, _)| AppId::parse(member).is_some_and(|member| self.owns(&member)));
        installed.or_else(owned).map(|(member, _)| member.clone()).unwrap_or_else(|| id.to_string())
    }
}
