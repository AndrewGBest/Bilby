//! The Settings page, and applying what is chosen there: language, country, layout,
//! sources, where downloads go.

use crate::gate::Guarded;
use crate::options::Picked;
use crate::text::{l, plural};
use crate::{i18n, sound, App, AppWindow, Shell, SourceChoice, Store, Theme, WindowsApp, ICON_PNG};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::{FormFactor, Os};
use crumpet_fetch::state::Settings;
use crumpet_fetch::{Catalog, Platform};
use crumpet_fetch_install::install::{self, Dirs};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// A change to the settings a PIN guards: family and adult content, and whatever
/// brings in programs or apps from somewhere new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    FamilyMode(bool),
    /// Family mode's age (0 for none).
    FamilyAge(u8),
    AdultOnHome(bool),
    AdultUncovered(bool),
    PinForInstalls(bool),
    AutoUpdate(bool),
    SetPin,
    RemovePin,
    /// A torrent search plugin, from a file or an address: a program that runs.
    AddPlugin(String),
    /// A list of apps on somebody's server.
    AddOwnSource(String),
    /// qBittorrent at an address, with a name and password.
    ConnectQbittorrent(String, String, String),
    /// Prowlarr or Jackett at an address, with its key.
    ConnectIndexers(String, String),
    /// One of the places apps come from, switched on or off.
    Source(String, bool),
    /// The Internet Archive's torrents searched, and those with no rights stated.
    ArchiveSearch(bool, bool),
}

/// The country the system is set to, for prices: the United States where it does not say.
pub(crate) fn system_country() -> String {
    sys_locale::get_locale()
        .and_then(|locale| crumpet_fetch::region::country_of(&locale))
        .or_else(crumpet_fetch::region::from_env)
        .unwrap_or_else(|| "US".to_string())
}

/// The language of ours that the system is set to; English when not asked to look.
pub(crate) fn system_language(look: bool) -> &'static str {
    match sys_locale::get_locale() {
        Some(locale) if look => i18n::for_locale(&locale),
        _ => "en",
    }
}

/// Show everything in this language from now on: the interface's own text and what
/// the code puts on screen.
pub(crate) fn apply_language(code: &str) {
    i18n::set_language(code);
    let _ = slint::select_bundled_translation(match i18n::language() {
        "en" => "",
        known => known,
    });
}

pub(crate) fn theme_mode(name: &str) -> i32 {
    match name {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

/// 0 decide for me, 1 desktop, 2 TV, 3 phone: the saved layout choice as the
/// interface shows it.
pub(crate) fn interface_mode(saved: &str) -> i32 {
    match saved {
        "desktop" => 1,
        "tv" => 2,
        "phone" => 3,
        _ => 0,
    }
}

/// The saved layout choices, in the order `interface_mode` numbers them.
const LAYOUTS: [&str; 4] = ["", "desktop", "tv", "phone"]; // (not shown)

/// The shape to behave as, given the saved layout choice and what was detected.
pub(crate) fn form_for(saved: &str, detected: FormFactor) -> FormFactor {
    match saved {
        "tv" => FormFactor::Tv,
        // "Desktop" on a phone still means the phone's own layout.
        "desktop" | "phone" if detected == FormFactor::Tv => FormFactor::Desktop,
        _ => detected,
    }
}

pub(crate) fn shell_for(form_factor: FormFactor) -> Shell {
    match form_factor {
        FormFactor::Desktop => Shell::Desktop,
        FormFactor::Mobile => Shell::Mobile,
        FormFactor::Tv => Shell::Tv,
    }
}

/// The layout to show, and whether it may follow the window's width. "Phone" is a
/// layout only: the phone's, at any width, while what is offered stays what suits
/// this device.
pub(crate) fn shell_chosen(saved: &str, form: FormFactor) -> (Shell, bool) {
    match saved {
        "phone" if form != FormFactor::Tv => (Shell::Mobile, false),
        _ => (shell_for(form), form != FormFactor::Tv),
    }
}

/// The source with this short name (`flathub`, `steam`).
pub(crate) fn source_named(name: &str) -> Option<SourceKind> {
    AppId::parse(&format!("{name}:x")).map(|id| id.source)
}

pub(crate) fn make_catalog(platform: &Platform, demo: bool, settings: &Settings, dirs: &Dirs) -> Arc<Catalog> {
    let mut catalog = if demo {
        Catalog::demo(platform.clone())
    } else {
        // A token typed into Settings wins over the environment.
        let token = Some(settings.github_token.clone())
            .filter(|t| !t.trim().is_empty())
            .or_else(|| std::env::var("GITHUB_TOKEN").ok());
        // Prices are those of the country the person chose, else the system's own.
        let country = crumpet_fetch::region::country(&settings.country).unwrap_or_else(system_country);
        Catalog::live_in(platform.clone(), token, dirs.cache.clone(), &country)
    };
    catalog.include_prereleases = settings.include_prereleases;
    catalog.show_everything = settings.show_everything;
    catalog.disabled = settings.disabled_sources.iter().filter_map(|name| source_named(name)).collect();
    catalog.use_own_sources(
        settings
            .own_sources
            .iter()
            .map(|own| crumpet_fetch::source::own::Added { name: own.name.clone(), url: own.url.clone() })
            .collect(),
    );
    catalog.use_torrent_plugins(crate::torrents::plugins_folder(dirs), dirs.cache.join("qbt"));
    // (The made-up demo catalog has it off already: the list names real apps.)
    catalog.essentials = catalog.essentials && !settings.hide_essentials;
    catalog.prefer = crumpet_fetch::compat::Prefer::named(&settings.prefer_kind);
    catalog.set_parental(crumpet_fetch::parental::Policy {
        family_mode: settings.family_mode,
        adult_on_home: settings.adult_on_home,
        up_to_age: settings.family_age,
    });
    // In the language Crumpet Store is being shown in, which is set before any catalog is made.
    catalog.use_flatpak(dirs.flatpak_roots.clone(), i18n::language());
    Arc::new(catalog)
}

/// The file a list of apps is saved to and brought in from, in the downloads folder.
pub(crate) const APP_LIST: &str = "crumpet-store-apps.json"; // (not shown)
/// The name Bilby saved it under, before it became Crumpet Store: still brought in.
const BILBYS_APP_LIST: &str = "bilby-apps.json"; // (not shown)

impl App {
    pub(crate) fn refresh_settings(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let settings = self.state().settings;
        store.set_theme_mode(theme_mode(&settings.theme));
        store.set_include_prereleases(settings.include_prereleases);
        store.set_show_ratings(!settings.hide_ratings);
        store.set_reviewer_number(self.state().reviewer.into());
        self.show_accepted(ui);
        store.set_plays_trailers(cfg!(not(target_os = "android")));
        store.set_openh264(!settings.no_openh264);
        store.set_check_updates_on_start(!settings.skip_update_check_on_start);
        // How often to look again while open: as one of the choices offered.
        store.set_check_every(match self.state().check_every_hours() {
            0 => 0,
            1 => 1,
            24 => 3,
            _ => 2,
        });
        store.set_sync_folder(settings.sync_folder.as_str().into());
        store.set_has_token(!settings.github_token.trim().is_empty());
        store.set_keys_in_file(self.keys_in_file);
        store.set_keys_in_keyring(self.keeper.all_in_keyring());
        store.set_keys_trouble(self.keeper.in_trouble());
        store.set_keyring_apps(self.keys_in_file && !self.keyrings_to_offer().is_empty());
        store.set_sounds(!settings.mute_sounds);
        store.set_language_packs(self.language_packs_line().into());
        store.set_gamepad(!settings.ignore_gamepad);
        store.set_wishlists(!settings.leave_wishlists);
        store.set_gog_galaxy(!settings.leave_galaxy);
        store.set_gog_playtime(!settings.leave_gog_playtime);
        // GOG games are started (and timed) by the store on Linux only.
        store.set_gog_playtime_possible(cfg!(target_os = "linux"));
        store.set_gog_galaxy_possible(crumpet_fetch_install::galaxy::release().is_some());
        store.set_show_essentials(!settings.hide_essentials);
        store.set_show_everything(settings.show_everything);
        // Offered only on the real device, where what it needs was looked for.
        let possible = self.real_device && self.platform.read().unwrap().could_run_windows();
        store.set_windows_possible(possible);
        // On Android, Crumpet Store is a new app beside Bilby: what Bilby copied for it
        // is pasted in (see `paste_from_bilby`).
        store.set_from_bilby(self.platform.read().unwrap().os == crumpet_fetch::platform::Os::Android);
        // Finding apps already here looks for AppImages, which only Linux has.
        store.set_can_find_apps(self.platform.read().unwrap().os == crumpet_fetch::platform::Os::Linux);
        store.set_windows_apps(possible && !settings.hide_windows_apps);
        // How they run: in general, and what each installed one does differently.
        use crumpet_fetch_install::winrun::{self, Choices, Proton};
        let general = Choices::read(&winrun::general_choices(&self.dirs));
        store.set_windows_proton(i32::from(general.proton == Proton::Ge));
        store.set_windows_overlay(general.overlay == Some(true));
        store.set_windows_gamemode(general.gamemode == Some(true));
        let on_path = |program: &str| self.dirs.programs.iter().any(|dir| dir.join(program).is_file());
        store.set_has_mangohud(on_path("mangohud"));
        store.set_has_gamemode(on_path("gamemoderun"));
        let installed: Vec<WindowsApp> = self
            .state()
            .library
            .iter()
            .filter_map(|app| {
                let folder = winrun::folder_of(&self.dirs, std::path::Path::new(app.path.as_deref()?))?;
                let own = Choices::read(&winrun::app_choices(&folder));
                Some(WindowsApp {
                    id: app.id.as_str().into(),
                    name: app.name.as_str().into(),
                    proton: match own.proton {
                        Proton::Unset => 0,
                        Proton::Standard => 1,
                        Proton::Ge => 2,
                    },
                    overlay: match own.overlay {
                        None => 0,
                        Some(true) => 1,
                        Some(false) => 2,
                    },
                })
            })
            .collect();
        store.set_windows_installed(ModelRc::new(VecModel::from(installed)));
        store.set_auto_update(settings.auto_update);
        store.set_close_to_tray(!settings.quit_on_close);
        store.set_prefer_kind(crumpet_fetch::compat::Prefer::named(&settings.prefer_kind).number());
        store.set_prefer_applies(self.platform.read().unwrap().os == crumpet_fetch::platform::Os::Linux);
        store.set_own_sources(ModelRc::new(VecModel::from(
            settings
                .own_sources
                .iter()
                .map(|own| SourceChoice {
                    id: own.url.as_str().into(),
                    label: l(own.name.as_str()),
                    on: true,
                    count: 0,
                })
                .collect::<Vec<_>>(),
        )));
        store.set_family_mode(settings.family_mode);
        store.set_family_age(i32::from(settings.family_age.unwrap_or(0)));
        store.set_adult_on_home(settings.adult_on_home);
        store.set_adult_uncovered(settings.adult_uncovered);
        store.set_has_pin(!settings.pin_hash.is_empty());
        store.set_pin_for_installs(settings.pin_for_installs);
        let steam = self.steam.read().unwrap().clone();
        // Steam is a desktop program: its library is offered wherever it runs.
        let os = self.platform.read().unwrap().os;
        store.set_steam_available(matches!(os, Os::Windows | Os::MacOs | Os::Linux));
        let gog = self.gog.read().unwrap().clone();
        store.set_gog_available(matches!(os, Os::Windows | Os::MacOs | Os::Linux));
        store.set_gog_signed_in(gog.is_some());
        store.set_gog_summary(l(gog.map(|a| format!("{} games", a.owned.len())).unwrap_or_default()));
        store.set_steam_signed_in(steam.is_some());
        // Steam, asked again unseen, no longer knew the sign-in: said here, and nowhere
        // louder, since nothing is lost but how fresh the hours are.
        let stale = steam.is_some() && self.steam_refreshed().is_some_and(|(_, outcome)| outcome == "nobody");
        store.set_steam_note(if stale {
            l("Steam no longer knows this device's sign-in, so your hours are as of the last one. Sign in again to bring them up to date.")
        } else {
            SharedString::new()
        });
        store.set_steam_summary(l(steam.map(|a| format!("{} games and tools", a.owned.len())).unwrap_or_default()));
        // A key kept to keep the hours up to date: said, with a way to remove it.
        if store.get_steam_key_state() == 0 && self.steam_key_kept().is_some() && store.get_steam_signed_in() {
            store.set_steam_key_state(4);
        }
        store.set_downloads_dir(self.downloads_folder().display().to_string().into());
        store.set_downloads_custom(!settings.downloads_dir.trim().is_empty());
        store.set_ask_where(settings.ask_where);
        store.set_show_welcome(!settings.welcomed);
        store.set_interface_mode(interface_mode(&settings.interface));
        // "System" first, then every language by its own name.
        let system = system_language(self.real_device);
        let own_name = |code: &str| {
            i18n::languages().into_iter().find(|(known, _)| *known == code).map(|(_, name)| name).unwrap_or("English")
        };
        let mut languages = vec![SourceChoice {
            id: SharedString::new(),
            label: format!("{} ({})", i18n::tr("System"), own_name(system)).into(),
            on: settings.language.is_empty(),
            count: 0,
        }];
        // A language written in letters this device may have no font for is also
        // named in Latin ones, so that its choice is never a row of empty boxes.
        // (Those names are for whoever cannot read the language yet: not translated.)
        let in_latin = |code: &str| match code {
            "ru" => " · Russian",  // (not shown)
            "zh" => " · Chinese",  // (not shown)
            "ja" => " · Japanese", // (not shown)
            "ko" => " · Korean",   // (not shown)
            "hi" => " · Hindi",    // (not shown)
            "ar" => " · Arabic",   // (not shown)
            _ => "",
        };
        languages.extend(i18n::languages().into_iter().map(|(code, name)| SourceChoice {
            id: code.into(),
            // A name written right to left would otherwise turn the whole label round
            // ("Arabic · العربية"): the label is set left to right, and the name
            // within it keeps its own direction (an isolate around it).
            label: match code {
                "ar" => format!("\u{200E}\u{2067}{name}\u{2069}{}", in_latin(code)).into(),
                _ => format!("{name}{}", in_latin(code)).into(),
            },
            on: settings.language == code,
            count: 0,
        }));
        store.set_cjk_text(matches!(i18n::language(), "zh" | "ja" | "ko"));
        store.set_language_name(
            languages.iter().find(|choice| choice.on).map(|choice| choice.label.clone()).unwrap_or_default(),
        );
        store.set_languages(ModelRc::new(VecModel::from(languages)));
        // The countries, the same way: the system's own first, named.
        let chosen = crumpet_fetch::region::country(&settings.country);
        let mut countries = vec![SourceChoice {
            id: SharedString::new(),
            label: format!("{} ({})", i18n::tr("System"), crumpet_fetch::region::name_of(&system_country())).into(),
            on: chosen.is_none(),
            count: 0,
        }];
        countries.extend(crumpet_fetch::region::countries().iter().map(|(code, name)| SourceChoice {
            id: code.into(),
            label: name.into(),
            on: chosen.as_deref() == Some(code.as_str()),
            count: 0,
        }));
        store.set_country_name(
            countries.iter().find(|choice| choice.on).map(|choice| choice.label.clone()).unwrap_or_default(),
        );
        store.set_countries(ModelRc::new(VecModel::from(countries)));
        store.set_sources(ModelRc::new(VecModel::from(
            self.catalog()
                .available_sources()
                .into_iter()
                .map(|kind| SourceChoice {
                    id: kind.prefix().into(),
                    label: l(kind.label()),
                    on: !settings.disabled_sources.iter().any(|name| name == kind.prefix()),
                    count: 0,
                })
                .collect::<Vec<_>>(),
        )));
        store.set_sources_safety(ModelRc::new(VecModel::from(
            self.catalog()
                .available_sources()
                .into_iter()
                .map(|kind| crate::safety::of_source(kind, kind.prefix(), &self.platform.read().unwrap().os_name))
                .collect::<Vec<_>>(),
        )));
        self.show_torrent_plugins(ui);
        self.show_torrent_client(ui);
        self.show_indexers(ui);
        // The person's own choice, or the system's: either one asking is enough.
        ui.global::<Theme>().set_reduce_motion(settings.reduce_motion || self.system_motion);
        store.set_system_reduce_motion(self.system_motion);
        store.set_can_register(self.self_program.is_some());
        store.set_in_menu(self.self_program.is_some() && install::self_entry_path(&self.dirs).is_file());
        self.refresh_quota(ui);
    }

    pub(crate) fn rebuild_catalog(&self) {
        let settings = self.state().settings;
        let fresh = (self.catalog_factory)(&self.platform.read().unwrap(), &settings, &self.dirs);
        // Ratings fetched earlier stay; the factory hands back a shared catalog, so the
        // old one's are passed on only where that is possible.
        let old = self.catalog();
        let fresh = match Arc::try_unwrap(fresh) {
            Ok(mut catalog) => {
                catalog.share_ratings_with(&old);
                Arc::new(catalog)
            }
            Err(shared) => shared,
        };
        *self.catalog.write().unwrap() = fresh;
        self.share_gog_library();
    }

    /// Use the desktop or the TV layout, now and from the next start on. `mode` is 0 to
    /// let the store decide, 1 for desktop, 2 for TV, 3 for the phone's layout.
    /// Choose the layout. Leaving the TV layout is asked about first: the one it
    /// leads to is for a mouse and keyboard, and with only a remote there may be no
    /// way back.
    pub fn set_interface(self: &Arc<Self>, ui: &AppWindow, mode: i32) {
        let name = LAYOUTS.get(mode as usize).copied().unwrap_or("");
        let on_tv = self.platform.read().unwrap().form_factor == FormFactor::Tv;
        if on_tv && form_for(name, self.detected) != FormFactor::Tv {
            self.ask(
                ui,
                1,
                "Leave the TV layout?",
                "The desktop layout is made for a mouse and keyboard. With only a remote, you may not be able to come back to this one.",
                Guarded::Interface(mode),
            );
            let store = ui.global::<Store>();
            store.set_gate_no(l("Stay"));
            store.set_gate_yes(l("Leave"));
            return;
        }
        self.apply_interface(ui, mode);
    }

    pub(crate) fn apply_interface(self: &Arc<Self>, ui: &AppWindow, mode: i32) {
        let name = LAYOUTS.get(mode as usize).copied().unwrap_or("");
        self.update_state(ui, |state| {
            state.settings.interface = name.to_string();
            // Having chosen is an answer to the question, too.
            state.settings.asked_about_tv = true;
        });
        let form = form_for(name, self.detected);
        let changed = {
            let mut platform = self.platform.write().unwrap();
            let changed = platform.form_factor != form;
            platform.form_factor = form;
            changed
        };
        if let Some(asking) = &self.asking {
            asking.on_tv(form == FormFactor::Tv);
        }
        let store = ui.global::<Store>();
        store.set_ask_tv(false);
        let (shell, adaptive) = shell_chosen(name, form);
        store.set_shell(shell);
        store.set_adaptive(adaptive);
        // A TV has no use for window borders; a desktop wants them back.
        if !self.inline {
            ui.window().set_fullscreen(form == FormFactor::Tv);
        }
        // The TV layout is designed dark; elsewhere the chosen theme applies.
        let theme = self.theme_override.clone().unwrap_or_else(|| self.state().settings.theme);
        ui.global::<Theme>().set_mode(if form == FormFactor::Tv { 2 } else { theme_mode(&theme) });
        store.set_page(0);
        store.set_details_open(false);
        if changed {
            // What suits a TV differs (TV builds first, websites on Linux), so the lists
            // are fetched again for the new shape.
            self.rebuild_catalog();
            self.collections.lock().unwrap().clear();
            self.load_collections(ui);
            let platform = self.platform.read().unwrap().clone();
            store.set_platform_title(l(platform.title()));
            store.set_device_name(l(platform.friendly()));
            self.refresh(ui);
        }
        self.refresh_settings(ui);
    }

    /// Keep the store's own app-menu entry in step with the setting: there, and pointing
    /// at the file it is running from, or gone.
    pub(crate) fn apply_menu_entry(&self, ui: &AppWindow) {
        let Some(program) = &self.self_program else { return };
        if self.state().settings.hide_from_menu {
            install::unregister_self(&self.dirs);
        } else if let Err(e) = install::register_self(&self.dirs, program, ICON_PNG) {
            self.toast(ui, &format!("Could not add Crumpet Store to the app menu: {e}"), true);
        }
    }

    /// Change the language Crumpet Store is shown in. An empty code means the system's own.
    pub fn set_language(self: &Arc<Self>, ui: &AppWindow, code: &str) {
        let known = code.is_empty() || i18n::languages().iter().any(|(known, _)| *known == code);
        if !known {
            return;
        }
        self.update_state(ui, |state| state.settings.language = code.to_string());
        apply_language(if code.is_empty() { system_language(self.real_device) } else { code });
        // What the stores are asked for changes with it, and so does everything the
        // code has already put on screen.
        self.rebuild_catalog();
        let store = ui.global::<Store>();
        let platform = self.platform.read().unwrap().clone();
        store.set_platform_title(l(platform.title()));
        store.set_device_name(l(platform.friendly()));
        self.refresh_settings(ui);
        self.show_system(ui, 0, "");
        self.load_collections(ui);
        self.refresh(ui);
        if store.get_details_open() {
            let id = store.get_app().id.to_string();
            self.open(ui, &id);
        }
    }

    /// The folder of an installed Windows app, by the app's id.
    pub(crate) fn windows_folder(&self, id: &str) -> Option<PathBuf> {
        let path = self.state().installed(id)?.path.clone()?;
        crumpet_fetch_install::winrun::folder_of(&self.dirs, std::path::Path::new(&path))
    }

    /// Change how Windows apps run: in general, or (given an id) for one app alone.
    /// The launchers read the choices each time they start, so nothing else changes.
    pub(crate) fn change_windows(
        &self,
        ui: &AppWindow,
        id: Option<&str>,
        change: impl FnOnce(&mut crumpet_fetch_install::winrun::Choices),
    ) {
        use crumpet_fetch_install::winrun::{self, Choices};
        let file = match id {
            None => winrun::general_choices(&self.dirs),
            Some(id) => match self.windows_folder(id) {
                Some(folder) => winrun::app_choices(&folder),
                None => return,
            },
        };
        let mut choices = Choices::read(&file);
        change(&mut choices);
        if let Err(e) = choices.write(&file) {
            self.toast(ui, &format!("That could not be saved: {e}"), true);
        }
        self.refresh_settings(ui);
    }

    /// Change the country whose prices the stores are asked for. An empty code means
    /// the system's own.
    pub fn set_country(self: &Arc<Self>, ui: &AppWindow, code: &str) {
        let known = code.is_empty() || crumpet_fetch::region::countries().iter().any(|(known, _)| known == code);
        if !known || self.state().settings.country == code {
            return;
        }
        self.update_state(ui, |state| state.settings.country = code.to_string());
        // The stores are asked afresh: what is on screen carries the old prices.
        self.rebuild_catalog();
        self.refresh_settings(ui);
        self.load_collections(ui);
        self.refresh(ui);
        let store = ui.global::<Store>();
        if store.get_details_open() {
            let id = store.get_app().id.to_string();
            self.open(ui, &id);
        }
    }

    /// The country after this one in the list (or before it), and round again: for a remote.
    pub fn step_country(self: &Arc<Self>, ui: &AppWindow, forward: bool) {
        let mut codes = vec![""];
        codes.extend(crumpet_fetch::region::countries().iter().map(|(code, _)| code.as_str()));
        let now = self.state().settings.country;
        let at = codes.iter().position(|code| *code == now).unwrap_or(0);
        let next = if forward { at + 1 } else { at + codes.len() - 1 } % codes.len();
        self.set_country(ui, codes[next]);
    }

    /// The language after this one in the list, and round again: for a remote.
    pub fn next_language(self: &Arc<Self>, ui: &AppWindow) {
        let mut codes = vec![""];
        codes.extend(i18n::languages().into_iter().map(|(code, _)| code));
        let now = self.state().settings.language;
        let at = codes.iter().position(|code| *code == now).unwrap_or(0);
        self.set_language(ui, codes[(at + 1) % codes.len()]);
    }

    /// Where downloads go: the folder the person chose in Settings, else the usual one.
    pub(crate) fn downloads_folder(&self) -> PathBuf {
        let chosen = self.state.lock().unwrap().settings.downloads_dir.trim().to_string();
        if chosen.is_empty() {
            self.dirs.downloads.clone()
        } else {
            PathBuf::from(chosen)
        }
    }

    /// Add a list of apps on the person's own server or storage, by its address. It
    /// is fetched first: something that is not such a list is refused with the reason.
    pub fn add_own_source(self: &Arc<Self>, ui: &AppWindow, url: &str) {
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        if self.state().settings.own_sources.iter().any(|own| own.url == url) {
            self.toast(ui, "That source is already among yours.", true);
            return;
        }
        self.toast(ui, "Looking at that address…", false);
        let address = url.clone();
        self.job(
            move |app| crumpet_fetch::source::own::look(app.catalog().http().as_ref(), &address),
            move |app, ui, found| match found {
                Ok((name, apps)) => {
                    // Two sources may not go by the same short name: their apps' ids would clash.
                    let taken = |candidate: &str| {
                        let slug = crumpet_fetch::source::own::slug(candidate);
                        app.state()
                            .settings
                            .own_sources
                            .iter()
                            .any(|own| crumpet_fetch::source::own::slug(&own.name) == slug)
                    };
                    let mut called = name.clone();
                    let mut n = 2;
                    while taken(&called) {
                        called = format!("{name} {n}");
                        n += 1;
                    }
                    let own = crumpet_fetch::state::OwnSource { name: called.clone(), url: url.clone() };
                    app.update_state(ui, |state| state.settings.own_sources.push(own));
                    app.rebuild_catalog();
                    app.collections.lock().unwrap().clear();
                    app.load_collections(ui);
                    app.refresh_settings(ui);
                    app.refresh(ui);
                    let apps = if apps == 1 { "1 app".to_string() } else { format!("{apps} apps") };
                    app.toast(ui, &format!("Added “{called}”: {apps}"), false);
                }
                Err(crumpet_fetch::Error::PlainHttp { url, host }) => {
                    app.ask_plain_http(ui, &url, &host, None, crate::gate::AfterPlainHttp::OwnSource(url.clone()))
                }
                Err(e) => app.toast(ui, &format!("Not added. {e}"), true),
            },
        );
    }

    /// Take one of the person's own sources away. What was installed from it stays.
    pub fn remove_own_source(self: &Arc<Self>, ui: &AppWindow, url: &str) {
        let url = url.to_string();
        self.update_state(ui, |state| state.settings.own_sources.retain(|own| own.url != url));
        self.rebuild_catalog();
        self.collections.lock().unwrap().clear();
        self.load_collections(ui);
        self.refresh_settings(ui);
        self.refresh(ui);
        self.toast(ui, "Source removed", false);
    }

    /// Measure what the store's own things take on the device, off the
    /// interface's thread: a large downloads folder takes a moment to add up.
    pub fn measure_storage(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        if store.get_storage_measuring() {
            return;
        }
        store.set_storage_measuring(true);
        let (downloads, library) = (self.downloads_folder(), self.state().library);
        self.job(
            move |app| crumpet_fetch_install::storage::measure(&app.dirs, &downloads, &library),
            |app, ui, report| {
                let store = ui.global::<Store>();
                let size = crumpet_fetch::model::human_size;
                let rooms: Vec<crate::Fact> = report
                    .rooms
                    .iter()
                    .map(|room| crate::Fact {
                        name: l(room.what),
                        value: format!("{}  ·  {}", size(room.bytes), room.place.display()).into(),
                    })
                    .collect();
                let apps: Vec<crate::Fact> = report
                    .largest
                    .iter()
                    .map(|(name, bytes)| crate::Fact { name: name.as_str().into(), value: size(*bytes).into() })
                    .collect();
                let spent: u64 = report.leftovers.iter().map(|(_, bytes)| bytes).sum();
                store.set_storage_left(if report.leftovers.is_empty() {
                    SharedString::new()
                } else {
                    l(format!(
                        "Installers of apps that are already installed are still in the downloads folder: {}, taking {}.",
                        report.leftovers.len(),
                        size(spent)
                    ))
                });
                store.set_storage_left_count(report.leftovers.len() as i32);
                *app.leftovers.lock().unwrap() = report.leftovers;
                store.set_storage_rooms(ModelRc::new(VecModel::from(rooms)));
                store.set_storage_apps(ModelRc::new(VecModel::from(apps)));
                store.set_storage_measuring(false);
                store.set_storage_measured(true);
            },
        );
    }

    /// Remove the installers the last look found left behind, and look again.
    pub fn remove_leftovers(self: &Arc<Self>, ui: &AppWindow) {
        let found = std::mem::take(&mut *self.leftovers.lock().unwrap());
        if found.is_empty() {
            return;
        }
        let (gone, bytes) = crumpet_fetch_install::storage::remove_leftovers(&found);
        let room = crumpet_fetch::model::human_size(bytes);
        self.toast(ui, &format!("Installers removed: {gone}. Room given back: {room}."), false);
        self.measure_storage(ui);
    }

    /// Write the person's apps and favourites to a file in the downloads folder,
    /// to carry to another device. Nothing of the settings goes with it.
    pub fn save_app_list(&self, ui: &AppWindow) {
        let folder = self.downloads_folder();
        let file = folder.join(APP_LIST);
        let written = std::fs::create_dir_all(&folder)
            .map_err(|e| e.to_string())
            .and_then(|_| self.state().backup_json().map_err(|e| e.to_string()))
            .and_then(|text| std::fs::write(&file, text).map_err(|e| e.to_string()));
        match written {
            Ok(()) => self.toast(ui, &format!("Your list of apps was saved to {}", file.display()), false),
            Err(e) => self.toast(ui, &format!("The list could not be saved: {e}"), true),
        }
    }

    /// Keep this device's list of apps in a folder kept in sync between the person's
    /// devices, and bring in the others' (see `crumpet_fetch_accounts::sync`). Empty to stop.
    pub fn set_sync_folder(&self, ui: &AppWindow, folder: &str) {
        let folder = folder.trim().to_string();
        if !folder.is_empty() && !std::path::Path::new(&folder).is_absolute() {
            return self.toast(ui, "Type the folder's full path.", true);
        }
        // Made now if it is not there (only now: see `sync::write`).
        if !folder.is_empty() {
            if let Err(e) = std::fs::create_dir_all(&folder) {
                return self.toast(ui, &format!("Crumpet Store could not write to that folder: {e}"), true);
            }
        }
        ui.global::<Store>().set_sync_problem(false);
        self.update_state(ui, |state| {
            if state.settings.device_id.is_empty() {
                state.settings.device_id = crumpet_fetch_accounts::sync::new_device_id();
            }
            state.settings.sync_folder = folder.clone();
        });
        ui.global::<Store>().set_sync_folder(folder.as_str().into());
        if folder.is_empty() {
            return self.toast(ui, "Your list is no longer kept in a folder.", false);
        }
        // Written now (it is written at every change after this), and the others read.
        let state = self.state();
        match crumpet_fetch_accounts::sync::write(std::path::Path::new(&folder), &state.settings.device_id, &state) {
            Ok(()) => {
                if !self.sync_now(ui) {
                    self.toast(
                        ui,
                        "Your list is kept in that folder now. Your other devices' lists there are read too.",
                        false,
                    );
                }
            }
            Err(e) => self.toast(ui, &format!("Crumpet Store could not write to that folder: {e}"), true),
        }
    }

    /// Bring in what the other devices' lists in the synced folder have that this one
    /// has not been offered yet: as favourites, each as this device has it. Whether
    /// anything came.
    pub fn sync_now(&self, ui: &AppWindow) -> bool {
        let state = self.state();
        if state.settings.sync_folder.is_empty() || state.settings.device_id.is_empty() {
            return false;
        }
        let folder = std::path::Path::new(&state.settings.sync_folder);
        let others = crumpet_fetch_accounts::sync::others(folder, &state.settings.device_id);
        let platform = self.platform.read().unwrap().clone();
        let (apps, seen) =
            crumpet_fetch_accounts::sync::new_here(&state, others, &self.catalog().active_sources(), &platform);
        if seen.is_empty() {
            return false;
        }
        let count = apps.len();
        self.update_state(ui, |state| {
            state.synced.extend(seen);
            state.favourites.extend(apps);
        });
        if count > 0 {
            self.refresh(ui);
            self.toast(
                ui,
                &format!(
                    "{} from your other devices are in your favourites. Install them all from there.",
                    plural(count, "app")
                ),
                false,
            );
        }
        count > 0
    }

    /// Read a list of apps from the downloads folder: one Crumpet Store saved on another
    /// device, or `winget export`'s file from a Windows computer (saved under the same
    /// name). Its apps become favourites here, each as this device has it, not library
    /// entries: they are not installed here yet ("Install them all" does that).
    pub fn bring_in_app_list(&self, ui: &AppWindow) {
        let file = self.downloads_folder().join(APP_LIST);
        let bilbys = self.downloads_folder().join(BILBYS_APP_LIST);
        let file = if !file.exists() && bilbys.exists() { bilbys } else { file };
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(_) => {
                return self.toast(
                    ui,
                    &format!("There is no list to bring in. Put the saved file at {}", file.display()),
                    true,
                )
            }
        };
        let Some(wanted) = crumpet_fetch_accounts::bundle::read(&text) else {
            return self.toast(ui, "That file is not a list of apps saved by Crumpet Store or by winget.", true);
        };
        let platform = self.platform.read().unwrap().clone();
        let here = crumpet_fetch_accounts::bundle::for_here(wanted, &self.catalog().active_sources(), &platform);
        let mut added = 0;
        self.update_state(ui, |state| {
            for app in here.apps {
                // What is already here, installed or marked, stays as it is.
                if state.installed(&app.id).is_none() && !state.is_favourite(&app.id) {
                    state.favourites.push(app);
                    added += 1;
                }
            }
        });
        self.refresh(ui);
        let mut said = match added {
            0 => "Everything on that list is already here.".to_string(),
            n => {
                format!("{} from your list are now in your favourites. Install them all from there.", plural(n, "app"))
            }
        };
        if !here.missing.is_empty() {
            said = format!("{said} No version for this device: {}.", here.missing.join(", "));
        }
        self.toast(ui, &said, !here.missing.is_empty() && added == 0);
    }

    /// Choose the folder downloads go to, with the system's own dialog.
    pub fn choose_downloads(&self, ui: &AppWindow) {
        match (self.picker)(&self.downloads_folder()) {
            Picked::Folder(folder) => self.set_downloads(ui, &folder.display().to_string()),
            Picked::Cancelled => {}
            Picked::NoDialog => self.toast(
                ui,
                "This system has no folder chooser Crumpet Store can call. Type the folder's path instead.",
                true,
            ),
        }
    }

    /// Set the folder downloads go to. Empty goes back to the usual one. A folder
    /// that cannot be made or written to is refused, with the reason.
    pub fn set_downloads(&self, ui: &AppWindow, path: &str) {
        let path = path.trim();
        if !path.is_empty() {
            let folder = PathBuf::from(path);
            let usable = folder.is_absolute()
                && std::fs::create_dir_all(&folder).is_ok()
                && std::fs::write(folder.join(".bilby-write-test"), b"").is_ok();
            let _ = std::fs::remove_file(folder.join(".bilby-write-test"));
            if !usable {
                self.toast(
                    ui,
                    "That folder cannot be used: it must be a full path that this account can write to.",
                    true,
                );
                return;
            }
        }
        let path = path.to_string();
        self.update_state(ui, |state| state.settings.downloads_dir = path);
        self.refresh_settings(ui);
        self.toast(ui, &format!("Downloads now go to {}", self.downloads_folder().display()), false);
    }

    /// Make one of the quiet sounds of moving about, unless they are switched off.
    pub fn play(&self, sound: sound::Sound) {
        if self.state.lock().unwrap().settings.mute_sounds {
            return;
        }
        if let Some(heard) = &self.heard {
            heard(sound);
            return;
        }
        #[cfg(not(target_os = "android"))]
        if !self.silent {
            self.player.get_or_init(sound::Player::start).play(sound);
        }
    }

    /// Change a family or adult-content setting, asking first where that is called for.
    pub fn request_setting(self: &Arc<Self>, ui: &AppWindow, change: Change) {
        use crumpet_fetch::parental::{to_change_settings, Gate};
        let settings = self.state().settings;
        let has_pin = !settings.pin_hash.is_empty();
        // Switching something off, or asking for no more than is already allowed,
        // needs no PIN: only what lets more in does.
        let stricter = match &change {
            Change::FamilyMode(on) | Change::PinForInstalls(on) => *on,
            // A younger age hides more; no age, or an older one, lets more in.
            Change::FamilyAge(age) => *age > 0 && settings.family_age.is_none_or(|now| *age <= now),
            Change::AdultOnHome(on) | Change::AdultUncovered(on) | Change::AutoUpdate(on) => !on,
            Change::Source(_, on) => !on,
            Change::ArchiveSearch(on, unstated) => {
                (!on || !settings.archive_off) && (!unstated || !settings.archive_stated_only)
            }
            Change::SetPin
            | Change::RemovePin
            | Change::AddPlugin(_)
            | Change::AddOwnSource(_)
            | Change::ConnectQbittorrent(..)
            | Change::ConnectIndexers(..) => false,
        };
        if to_change_settings(has_pin, stricter) == Gate::Pin {
            self.ask(ui, 2, "Enter the PIN", "The PIN guards these settings.", Guarded::Setting(change));
            return;
        }
        // Without a PIN, asking for adult things on the home page is itself the
        // question of being an adult.
        if change == Change::AdultUncovered(true) && !settings.adult_confirmed {
            let text = "This shows things meant for adults as they are, with nothing covered. Are you 18 or over?";
            self.ask(ui, 1, "Adult content", text, Guarded::Setting(change));
            return;
        }
        if change == Change::AdultOnHome(true) && !settings.adult_confirmed {
            let text = "This shows things meant for adults on the home page, covered until chosen. Are you 18 or over?";
            self.ask(ui, 1, "Adult content", text, Guarded::Setting(change));
            return;
        }
        self.apply_setting(ui, change);
    }

    /// At the start: the settings file was not what it should be, and what became of it.
    pub(crate) fn say_how_settings_opened(&self, ui: &AppWindow, opened: &crumpet_fetch::state::Opened) {
        use crumpet_fetch::state::Opened;
        match opened {
            Opened::Read | Opened::Fresh => {}
            Opened::SetAside(aside) => self.toast(
                ui,
                &format!(
                    "Your settings file was damaged, so Crumpet Store started afresh. The old one is kept as {}.",
                    aside.display()
                ),
                true,
            ),
            Opened::Unreadable(why) => self.toast(
                ui,
                &format!("Crumpet Store could not read your settings file ({why}). Nothing will be saved until it can, so that your library and settings in it are not lost."),
                true,
            ),
        }
    }

    /// Switch one of the places apps come from on or off.
    pub(crate) fn set_source(self: &Arc<Self>, ui: &AppWindow, name: &str, on: bool) {
        self.update_state(ui, |state| {
            state.settings.disabled_sources.retain(|n| n != name);
            if !on {
                state.settings.disabled_sources.push(name.to_string());
            }
        });
        // What is listed depends on it: build the catalog again and redraw.
        self.rebuild_catalog();
        self.collections.lock().unwrap().clear();
        self.load_collections(ui);
        self.refresh(ui);
        self.refresh_settings(ui);
    }

    pub(crate) fn apply_setting(self: &Arc<Self>, ui: &AppWindow, change: Change) {
        match change {
            Change::AddPlugin(from) => return self.add_torrent_plugin(ui, &from),
            Change::AddOwnSource(address) => return self.add_own_source(ui, &address),
            Change::ConnectQbittorrent(address, name, password) => {
                return self.connect_qbittorrent(ui, &address, &name, &password)
            }
            Change::ConnectIndexers(address, key) => return self.connect_indexers(ui, &address, &key),
            Change::Source(name, on) => return self.set_source(ui, &name, on),
            Change::ArchiveSearch(on, unstated) => return self.set_archive_search(ui, on, unstated),
            Change::SetPin => {
                *self.pending.lock().unwrap() = None;
                let store = ui.global::<Store>();
                store.set_gate_title(l("Choose a PIN"));
                store.set_gate_text(
                    l("Four digits. It will be asked for to change these settings, to open adult content and to add places apps come from."),
                );
                store.set_gate_error(SharedString::new());
                store.set_gate(3);
                return;
            }
            Change::RemovePin => {
                self.update_state(ui, |state| {
                    state.settings.pin_hash.clear();
                    state.settings.pin_salt.clear();
                    state.settings.pin_for_installs = false;
                });
                self.adult_unlocked.store(false, Ordering::SeqCst);
                self.toast(ui, "The PIN is removed", false);
            }
            Change::FamilyMode(on) => {
                self.update_state(ui, |state| state.settings.family_mode = on);
                let said = if on { "Family mode is on: nothing for adults is shown" } else { "Family mode is off" };
                self.toast(ui, said, false);
            }
            Change::FamilyAge(age) => {
                self.update_state(ui, |state| state.settings.family_age = Some(age).filter(|age| *age > 0));
            }
            Change::AdultOnHome(on) => {
                self.update_state(ui, |state| {
                    state.settings.adult_on_home = on;
                    state.settings.adult_confirmed |= on;
                });
            }
            Change::AdultUncovered(on) => {
                self.update_state(ui, |state| {
                    state.settings.adult_uncovered = on;
                    state.settings.adult_confirmed |= on;
                });
            }
            Change::AutoUpdate(on) => {
                self.update_state(ui, |state| state.settings.auto_update = on);
                self.refresh_settings(ui);
                if on {
                    // Start now with whatever is waiting.
                    self.offered.store(false, Ordering::SeqCst);
                    self.check_everything(ui);
                }
                return;
            }
            Change::PinForInstalls(on) => {
                if on && self.state().settings.pin_hash.is_empty() {
                    self.toast(ui, "Set a PIN first", true);
                } else {
                    self.update_state(ui, |state| state.settings.pin_for_installs = on);
                }
            }
        }
        // What is listed depends on it: build the catalog again and redraw.
        self.rebuild_catalog();
        self.collections.lock().unwrap().clear();
        self.load_collections(ui);
        self.refresh_settings(ui);
        self.refresh(ui);
    }
}

impl App {
    /// Take in what Bilby copied for Crumpet Store, on Android (see
    /// `crumpet_fetch::state::from_moving`): its library, favourites and settings join
    /// what is here. Sign-ins never come across: the person signs in again.
    pub fn paste_from_bilby(&self, ui: &AppWindow, text: &str) {
        let Some(moved) = crumpet_fetch::state::from_moving(text) else {
            self.toast(
                ui,
                "That is not what Bilby copied. In Bilby, press Copy for Crumpet Store, then paste it here.",
                true,
            );
            return;
        };
        self.update_state(ui, |state| {
            for app in moved.library {
                if state.installed(&app.id).is_none() {
                    state.library.push(app);
                }
            }
            for favourite in moved.favourites {
                if !state.favourites.iter().any(|one| one.id.eq_ignore_ascii_case(&favourite.id)) {
                    state.favourites.push(favourite);
                }
            }
            // Bilby's choices, but this device's own sign-ins (none come across).
            let mut settings = moved.settings;
            let here = &state.settings;
            settings.github_token = here.github_token.clone();
            settings.indexers_key = here.indexers_key.clone();
            settings.qbittorrent_password = here.qbittorrent_password.clone();
            settings.keys_id = here.keys_id.clone();
            settings.pin_hash = here.pin_hash.clone();
            settings.pin_salt = here.pin_salt.clone();
            settings.welcomed = true;
            state.settings = settings;
            state.accepted = moved.accepted;
            if state.recent_searches.is_empty() {
                state.recent_searches = moved.recent_searches;
            }
        });
        self.refresh_settings(ui);
        self.refresh(ui);
        self.toast(
            ui,
            "Your library, favourites and settings from Bilby are here. Sign in again where you were signed in.",
            false,
        );
    }
}
