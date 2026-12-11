//! Run recipes on an app's page: which one a Windows program is set up with, the
//! person's choice of another or of none, and their word on whether it worked
//! (see `crumpet_fetch::runrecipe`).

use crate::{l, App, AppWindow, RecipeRow, Store};
use crumpet_fetch::model::InstallOption;
use crumpet_fetch::runrecipe::{self, Offer};
use crumpet_fetch_install::winrun;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::sync::Arc;

/// Where the question "did it work?" stands, as the page reads it.
pub(crate) const NO_QUESTION: i32 = 0;
pub(crate) const QUESTION: i32 = 1;
pub(crate) const ASKING_LEAVE: i32 = 2;
const SENDING: i32 = 3;
const THANKED: i32 = 4;

/// What people have said of a recipe, in a line.
fn said_of(offer: &Offer, system: &str) -> String {
    let none = || l("Nobody has said yet whether it works").to_string();
    if offer.own {
        return l("Your own recipe").to_string();
    }
    let Some(record) = &offer.record else { return none() };
    let (here, everywhere) = (record.on(system), record.everywhere());
    let line = match (here.0 + here.1, everywhere.0 + everywhere.1) {
        (0, 0) => return none(),
        (0, all) => {
            l(format!("Works for {} of {} people, none of them on a system like yours", everywhere.0, all)).to_string()
        }
        (mine, _) => l(format!("Works for {} of {} people on systems like yours", here.0, mine)).to_string(),
    };
    match record.last.is_empty() {
        true => line,
        false => format!("{line}  ·  {}", record.last),
    }
}

impl App {
    /// The kind of system people's words about recipes are counted by, for the
    /// device the store is showing for.
    fn recipe_system(&self) -> String {
        let platform = self.platform.read().unwrap();
        let family =
            platform.linux.as_ref().map(|linux| linux.family).unwrap_or(crumpet_fetch::platform::LinuxFamily::Other);
        runrecipe::system_of(family).to_string()
    }

    /// Nothing of the last page's recipes is left.
    pub(crate) fn clear_recipes(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        store.set_recipes(ModelRc::new(VecModel::<RecipeRow>::default()));
        store.set_recipes_open(false);
        store.set_recipe_name("".into());
        store.set_vote_state(NO_QUESTION);
        store.set_vote_issue(0);
    }

    /// The Windows installer this page would run here, if that is what it offers:
    /// its file's name and where it comes from.
    fn windows_installer(&self) -> Option<(String, String)> {
        let current = self.current.lock().unwrap();
        let option: &InstallOption = current.release()?.options.first()?;
        (option.plan.action == crumpet_fetch_install::install::Action::WindowsApp)
            .then(|| (option.asset.name.clone(), option.asset.url.clone()))
    }

    /// Show the recipes that fit the open app, which of them it is set up with, and
    /// (for one that is installed with a recipe others share) the question whether
    /// it worked.
    pub(crate) fn load_recipes(self: &Arc<Self>, ui: &AppWindow) {
        self.clear_recipes(ui);
        let this = ui.global::<Store>().get_app().id.to_string();
        let Some((name, url)) = self.windows_installer() else {
            *self.recipe_pieces.lock().unwrap() = Some((this, Vec::new()));
            self.show_agreements(ui);
            return;
        };
        // Not known until read: an install waits for it (see `agreements_for`).
        *self.recipe_pieces.lock().unwrap() = None;
        self.show_agreements(ui);
        let folder = winrun::folder_for(&self.dirs, &url);
        let installed = self.windows_folder(&this).is_some();
        let voted = self.state().settings.recipe_votes;
        self.job(
            move |app| {
                let own = app.dirs.config.join("run-recipes");
                Ok((runrecipe::offers(app.catalog().http().as_ref(), &own, &name, &url), app.recipe_system()))
            },
            move |app, ui, found: crumpet_fetch::Result<(Vec<Offer>, String)>| {
                let store = ui.global::<Store>();
                if store.get_app().id != this.as_str() {
                    return;
                }
                let (offers, system) = found.unwrap_or_default();
                let chosen = runrecipe::chosen(&app.dirs.config, &winrun::key_of(&folder));
                // What an install would put in, whose licences it accepts: said on the
                // page, and asked about before it goes ahead.
                let pieces = runrecipe::pick(&offers, chosen.as_deref(), &system)
                    .map(|offer| offer.recipe.winetricks.clone())
                    .unwrap_or_default();
                *app.recipe_pieces.lock().unwrap() = Some((this.clone(), pieces));
                app.show_agreements(ui);
                if offers.is_empty() {
                    return;
                }
                // What it is set up with: for one that is installed, what was really
                // followed; else what an install would follow.
                let would = runrecipe::pick(&offers, chosen.as_deref(), &system).map(|offer| offer.recipe.id.clone());
                let used = if installed { winrun::recipe_of(&folder) } else { would };
                let unasked = runrecipe::pick(&offers, None, &system).map(|offer| offer.recipe.id.clone());
                let mut rows: Vec<RecipeRow> = offers
                    .iter()
                    .map(|offer| RecipeRow {
                        id: offer.recipe.id.as_str().into(),
                        name: offer.recipe.name.as_str().into(),
                        said: said_of(offer, &system).into(),
                        notes: offer.recipe.notes.as_str().into(),
                        chosen: used.as_deref() == Some(offer.recipe.id.as_str()),
                        usual: unasked.as_deref() == Some(offer.recipe.id.as_str()),
                    })
                    .collect();
                rows.push(RecipeRow {
                    id: "".into(),
                    name: l("No recipe"),
                    said: l("Proton as it comes. Most programs need nothing more."),
                    notes: "".into(),
                    chosen: used.is_none(),
                    usual: unasked.is_none(),
                });
                let name = rows.iter().find(|row| row.chosen).map(|row| row.name.clone()).unwrap_or_default();
                store.set_recipe_name(name);
                store.set_recipes(ModelRc::new(VecModel::from(rows)));
                // Did it work? Asked of one that is installed with a shared recipe
                // that has somewhere to say it, once.
                let asked_of = offers
                    .iter()
                    .find(|offer| installed && !offer.own && used.as_deref() == Some(offer.recipe.id.as_str()));
                if let Some(offer) = asked_of {
                    let issue = offer.record.as_ref().map(|record| record.issue).unwrap_or(0);
                    if issue != 0 && !voted.contains(&offer.recipe.id) {
                        store.set_vote_issue(i32::try_from(issue).unwrap_or(0));
                        store.set_vote_state(QUESTION);
                    }
                }
            },
        );
    }

    /// The person chose a recipe for the open app ("" for none). It is kept for the
    /// next install; for one that is installed, what the recipe sets changes now.
    pub fn choose_recipe(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let Some((name, url)) = self.windows_installer() else { return };
        let folder = winrun::folder_for(&self.dirs, &url);
        let this = ui.global::<Store>().get_app().id.to_string();
        let installed = self.windows_folder(&this).is_some();
        let id = id.to_string();
        self.job(
            move |app| {
                runrecipe::choose(&app.dirs.config, &winrun::key_of(&folder), Some(&id))?;
                if !installed {
                    return Ok(false);
                }
                let own = app.dirs.config.join("run-recipes");
                let offers = runrecipe::offers(app.catalog().http().as_ref(), &own, &name, &url);
                let recipe = offers.iter().find(|offer| offer.recipe.id == id).map(|offer| &offer.recipe);
                winrun::set_recipe(&folder, recipe)?;
                // Is there something only an install puts in?
                Ok(recipe.is_some_and(|recipe| !recipe.winetricks.is_empty() || !recipe.files.is_empty()))
            },
            move |app, ui, done: crumpet_fetch::Result<bool>| match done {
                Ok(again) => {
                    app.load_recipes(ui);
                    if again {
                        app.toast(ui, "Chosen. Install it again to put in what this recipe needs.", false);
                    }
                }
                Err(e) => app.toast(ui, &format!("That could not be kept: {e}"), true),
            },
        );
    }

    /// The person said whether the recipe got the program working. It is filed
    /// under their GitHub name on the recipe's issue; where their sign-in may not
    /// write yet, they are asked for that first and it is sent when they agree.
    pub fn vote(self: &Arc<Self>, ui: &AppWindow, works: bool) {
        let store = ui.global::<Store>();
        store.set_vote_works(works);
        let settings = self.state().settings;
        let token = self.state().sign_ins.github_token.trim().to_string();
        if token.is_empty() || !settings.github_writes {
            store.set_vote_state(ASKING_LEAVE);
            return;
        }
        let this = store.get_app().id.to_string();
        let Some(folder) = self.windows_folder(&this) else { return };
        let Some(recipe) = winrun::recipe_of(&folder) else { return };
        let proton = match winrun::proton_for(&folder) {
            Some(_) => "ge",    // (not shown)
            None => "standard", // (not shown)
        };
        let vote = crumpet_fetch::report::Vote {
            issue: u64::try_from(store.get_vote_issue()).unwrap_or(0),
            works,
            system: self.recipe_system(),
            proton: proton.to_string(),
        };
        store.set_vote_state(SENDING);
        self.job(
            move |app| vote.file(app.catalog().http().as_ref(), &token),
            move |app, ui, filed| {
                let store = ui.global::<Store>();
                let still_here = store.get_app().id == this.as_str();
                match filed {
                    Ok(()) => {
                        app.update_state(ui, |state| state.settings.recipe_votes.push(recipe));
                        if still_here {
                            store.set_vote_state(THANKED);
                        }
                        app.toast(
                            ui,
                            "Sent under your GitHub name. Thank you: it helps the next person choose.",
                            false,
                        );
                    }
                    Err(e) if crumpet_fetch::report::needs_permission(&e) => {
                        app.update_state(ui, |state| state.settings.github_writes = false);
                        if still_here {
                            store.set_vote_state(ASKING_LEAVE);
                        }
                    }
                    Err(e) => {
                        if still_here {
                            store.set_vote_state(QUESTION);
                        }
                        app.toast(ui, &format!("It could not be sent: {e}"), true);
                    }
                }
            },
        );
    }
}
