//! Building the window and connecting each thing the interface can ask for to the
//! code that does it.

use crate::accounts::signin_window;
#[cfg(target_os = "linux")]
use crate::activation::wayland_activation;
use crate::options::{restart_device, system_picker, CatalogFactory, Options};
use crate::pictures::{own_icon, OWN_PICTURE};
use crate::settings::{
    apply_language, form_for, make_catalog, shell_chosen, source_named, system_language, theme_mode, Change,
};
use crate::state::{Settings, State};
use crate::text::l;
use crate::{askpass, i18n, osk, sound, App, AppWindow, Current, Elsewhere, Fact, Shell, Store, Theme, UpdateTable};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::platform::FormFactor;
use crumpet_fetch::{Error, Platform};
use crumpet_fetch_install::install::{self, Dirs};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Create the window and wire it to the catalog, without starting the event loop.
pub fn build(options: &Options) -> Result<(AppWindow, Arc<App>), Box<dyn std::error::Error>> {
    let mut platform = options.platform.clone().unwrap_or_else(Platform::detect);
    let detected = platform.form_factor;
    let mut dirs = options.dirs.clone().unwrap_or_else(Dirs::for_current_user);
    // What is kept about an unfinished download goes where only Crumpet Store writes, not
    // beside it in the downloads folder. (Each test has folders of its own.)
    if !options.inline {
        crumpet_fetch::http::keep_resume_notes_in(&dirs.cache.join("resume")); // (not shown)
    }
    // Parcels left from a run that ended mid-install are of no use to this one.
    crumpet_fetch_install::install::sweep_parcels(&dirs);
    // The made-up catalog and a preview of another device never look at what is
    // really on this computer: not at its Flatpaks either, which would otherwise
    // turn up in a made-up library, even a phone's. (A test brings folders of its own.)
    if (options.demo || options.platform.is_some()) && options.dirs.is_none() {
        dirs.flatpak_roots = vec![dirs.cache.join("no-flatpaks")]; // (not shown)
    }
    // On a real Linux device, what needs the system's password goes through a
    // stand-in that asks for it on screen when the TV layout is showing (see
    // `askpass`), since nobody can type in the system's own prompt with a remote.
    let asking = (cfg!(target_os = "linux") && !options.demo && options.platform.is_none() && options.dirs.is_none())
        .then(|| askpass::set_up(&dirs.cache.join("askpass")))
        .flatten();
    if let Some(asking) = &asking {
        dirs.elevate = asking.elevate.clone();
    }
    // The demo catalog gets its own library so fictional apps never mix with real ones.
    let state_path = crate::files_of(options, &dirs);
    let (mut state, opened) = State::open(&state_path);
    // The library file as it is, apart from what an older settings file added to the
    // state just now: what differs from this later is another client's doing.
    let library_on_disk = match opened {
        crate::state::Opened::Read | crate::state::Opened::Fresh if state_path.library.exists() => {
            crumpet_fetch::library::Library::open(&state_path.library).0
        }
        _ => Default::default(),
    };
    // Sign-ins are kept in the system's keyring where one answers. Only the real
    // device asks it: the demo and a preview of another device keep to a file of their
    // own, and a test says where.
    let real = options.platform.is_none() && !options.demo;
    if real && state.sign_ins.keys_id.is_empty() {
        state.sign_ins.keys_id = crumpet_fetch_accounts::sync::new_device_id();
    }
    let vault: Arc<dyn crumpet_fetch_accounts::secrets::Vault> = match &options.vault {
        Some(vault) => vault.clone(),
        None if real => crumpet_fetch_accounts::secrets::open(&dirs.config, &state.sign_ins.keys_id),
        None => Arc::new(crumpet_fetch_accounts::secrets::FileVault::new(dirs.config.join("secrets.json"))),
    };
    let keeper = crumpet_fetch_accounts::secrets::Keeper::new(vault);
    keeper.fill(&mut state.sign_ins, crumpet_fetch_accounts::secrets::AT_START);
    // Worth saying only where a keyring could be had: a phone keeps each app's files
    // from the others by itself.
    let keys_in_file = keeper.place() == crumpet_fetch_accounts::secrets::Place::File
        && (real || options.vault.is_some())
        && !matches!(platform.os, crumpet_fetch::platform::Os::Android | crumpet_fetch::platform::Os::Ios);
    // A list of the person's own that they added over plain http, having been asked
    // then, is read over it again without asking each time.
    for own in state.settings.own_sources.iter().filter(|own| own.url.starts_with("http://")) {
        crumpet_fetch::http::allow_plain_http(&own.url);
    }
    // Which layout: the command line first, then the choice saved in Settings, then
    // what the device looks like. The TV layout also means "prefer TV builds".
    match options.shell {
        Some(Shell::Tv) => platform.form_factor = FormFactor::Tv,
        Some(_) if platform.form_factor == FormFactor::Tv => platform.form_factor = FormFactor::Desktop,
        Some(_) => {}
        None => platform.form_factor = form_for(&state.settings.interface, detected),
    }
    // Windows programs, set up to run here through Proton: only on the real device,
    // where the settings ask for it and what it needs is there.
    if options.platform.is_none() && !options.demo {
        platform.offer_windows(!state.settings.hide_windows_apps);
    }
    // A controller with nothing else pointing at a TV: worth one question.
    let ask_tv = options.shell.is_none()
        && platform.form_factor == FormFactor::Desktop
        && state.settings.interface.is_empty()
        && !state.settings.asked_about_tv
        && options
            .controller
            .unwrap_or_else(|| options.platform.is_none() && crumpet_fetch::platform::controller_attached());
    let demo = options.demo;
    let catalog_factory: CatalogFactory = options.catalog_factory.clone().unwrap_or_else(|| {
        Arc::new(move |platform: &Platform, settings: &Settings, token: &str, dirs: &Dirs| {
            make_catalog(platform, demo, settings, token, dirs)
        })
    });
    // The language: what was asked for this once, else what was chosen in Settings,
    // else the system's own on a real device (a preview of another device, and every
    // test, is in English). Known before the catalog is made: the stores are asked
    // for names and descriptions in it.
    let language = options
        .language
        .clone()
        .or_else(|| Some(state.settings.language.clone()))
        .filter(|code| !code.is_empty())
        .unwrap_or_else(|| system_language(options.platform.is_none()).to_string());
    i18n::set_language(&language);
    let catalog = catalog_factory(&platform, &state.settings, &state.sign_ins.github_token, &dirs);

    let ui = AppWindow::new()?;
    // Slint's own text follows, now that there is a window to follow it.
    apply_language(&language);
    let store = ui.global::<Store>();
    // A forced interface stays put; otherwise desktop and mobile follow the window
    // width, unless the phone's layout was chosen.
    let (shell, adaptive) = match options.shell {
        Some(shell) => (shell, false),
        None => shell_chosen(&state.settings.interface, platform.form_factor),
    };
    store.set_shell(shell);
    store.set_adaptive(adaptive);
    store.set_ask_tv(ask_tv);
    store.set_demo(options.demo);
    store.set_app_version(env!("CARGO_PKG_VERSION").into());
    store.set_platform_title(l(platform.title()));
    store.set_device_name(l(platform.friendly()));
    let mut facts = platform.facts();
    let sources: Vec<_> = catalog.active_sources().iter().map(|s| s.label()).collect();
    facts.push(("Sources".to_string(), sources.join(", ")));
    store.set_facts(ModelRc::new(VecModel::from(
        facts.into_iter().map(|(name, value)| Fact { name: l(name), value: value.into() }).collect::<Vec<_>>(),
    )));

    // A demo or a preview of another device must never look at, let alone change, the
    // real system: it gets a made-up one.
    let pretend = options.demo || options.platform.is_some();
    crumpet_fetch::icons::forget_moved(&dirs.cache.join("icons"));
    crumpet_fetch::icons::forget_small(&dirs.cache.join("icons"));
    let host: Arc<dyn crumpet_fetch_install::os::Host> = match &options.host {
        Some(host) => host.clone(),
        None if pretend => Arc::new(crumpet_fetch_install::os::demo_host(&platform)),
        None => match &asking {
            Some(asking) => Arc::new(askpass::AskingHost {
                inner: crumpet_fetch_install::os::RealHost,
                elevate: asking.elevate.clone(),
            }),
            None => Arc::new(crumpet_fetch_install::os::RealHost),
        },
    };
    let mut system = crumpet_fetch_install::os::describe(host.as_ref(), &platform);
    if pretend && !options.demo && options.host.is_none() {
        system.note = format!("This is a preview of another device, so these details are made up. {}", system.note);
    }

    let torrent_folders = (dirs.downloads.clone(), dirs.config.join("torrent-client"));
    let torrent_share = state.settings.torrent_share;
    // Where language packs for translating reviews are kept: beside the settings,
    // since the person asked for each and it is theirs to keep.
    let packs_folder = dirs.config.join("language-packs"); // (not shown)
    let app = Arc::new(App {
        ui: ui.as_weak(),
        catalog: RwLock::new(catalog),
        platform: RwLock::new(platform),
        detected,
        theme_override: options.theme.clone(),
        inline: options.inline,
        toasts_stay: options.screenshot.is_some() || options.report.is_some(),
        dirs,
        state_unreadable: match &opened {
            crate::state::Opened::Unreadable(why) => Some(why.clone()),
            _ => None,
        },
        slow_drawing: std::sync::atomic::AtomicBool::new(false),
        me: std::sync::OnceLock::new(),
        refreshed: std::sync::atomic::AtomicBool::new(false),
        refresh_due: std::sync::atomic::AtomicBool::new(false),
        state_path,
        state: Mutex::new(state),
        library_on_disk: Mutex::new(library_on_disk),
        library_stamp: Mutex::new(None),
        library_stale: Mutex::new(None),
        keeper,
        keys_in_file,
        // Asked of the real device only: a preview of another has no desktop to ask.
        plasma: real && crumpet_fetch::platform::plasma_session(&|name| std::env::var(name).ok()),
        results: Mutex::new((String::new(), Vec::new())),
        updates: Mutex::new(UpdateTable::default()),
        last_checked: AtomicU64::new(0),
        current: Mutex::new(Current::default()),
        search_generation: AtomicU64::new(0),
        details_generation: AtomicU64::new(0),
        install_when_loaded: Mutex::new(None),
        toast_generation: Arc::new(AtomicU64::new(0)),
        cancel_install: Mutex::new(Arc::new(AtomicBool::new(false))),
        install_changes_system: AtomicBool::new(false),
        pausing: AtomicBool::new(false),
        pause_next: AtomicBool::new(false),
        paused: Mutex::new(Vec::new()),
        cancel_hidden: Mutex::new(Arc::new(AtomicBool::new(false))),
        hidden_downloads: std::sync::atomic::AtomicUsize::new(0),
        same_asked: Mutex::new(String::new()),
        install_started: Mutex::new(None),
        installing: Mutex::new(None),
        real_device: options.platform.is_none(),
        system_motion: options.platform.is_none() && crumpet_fetch::platform::system_reduces_motion(),
        osk: Mutex::new(osk::Model::default()),
        handoff: Mutex::new(None),
        handoff_generation: std::sync::atomic::AtomicU64::new(0),
        asking,
        password: Mutex::new(String::new()),
        password_reply: Mutex::new(None),
        store_app: match &options.store_app {
            Some(id) => AppId::parse(id),
            None if options.demo => None,
            None => Some(AppId::new(SourceKind::GitHub, crumpet_fetch::catalog::STORE_REPOSITORY)),
        },
        update_queue: Mutex::new(std::collections::VecDeque::new()),
        browsing: Mutex::new(None),
        browsing_lists: Mutex::new(Vec::new()),
        seen_rows: Mutex::new(Default::default()),
        kind_filter: Mutex::new(None),
        download_queue: Mutex::new(std::collections::VecDeque::new()),
        unattended: std::sync::atomic::AtomicBool::new(false),
        pictures_requested: Mutex::new(HashSet::new()),
        art_asked: Mutex::new(HashSet::new()),
        picture_failures: Mutex::new(HashMap::new()),
        opener: options.opener.clone().unwrap_or_else(|| Arc::new(install::open_with_system)),
        times_play: options.launcher.is_none(),
        launcher: options.launcher.clone().unwrap_or_else(|| Arc::new(install::launch)),
        runner: options.runner.clone().unwrap_or_else(|| Arc::new(install::launch_with)),
        icon_urls: Mutex::new(HashMap::new()),
        source_facts: Mutex::new(HashMap::new()),
        catalog_factory,
        host,
        system,
        system_check: Mutex::new(None),
        collections: Mutex::new(Vec::new()),
        later: Mutex::new(Vec::new()),
        later_asked: AtomicBool::new(false),
        later_paging: Mutex::new(HashMap::new()),
        later_empty: std::sync::atomic::AtomicU32::new(0),
        later_starts: std::sync::atomic::AtomicUsize::new(0),
        collections_in: AtomicBool::new(false),
        later_wanted: AtomicBool::new(false),
        self_program: options.self_program.clone(),
        signin_generation: AtomicU64::new(0),
        steam_libraries: options.steam_libraries.clone(),
        result_filter: Mutex::new(None),
        result_refine: Mutex::new((0, false)),
        pinned: Mutex::new(None),
        alternate_versions: Mutex::new(HashMap::new()),
        lead_why: Mutex::new(HashMap::new()),
        signin: options.signin.clone().unwrap_or_else(|| Arc::new(signin_window)),
        scanned: options.scanned.clone(),
        signin_ready: options.signin.is_some()
            || (cfg!(not(target_os = "android")) && crate::accounts::signin_command().is_some()),
        // The demo is a made-up device with everything in place, unless told otherwise.
        fuse: std::sync::RwLock::new(options.fuse.unwrap_or_else(|| match options.demo {
            true => crumpet_fetch_install::needs::Fuse { library: true, mounter: true },
            false => crumpet_fetch_install::needs::fuse_here(),
        })),
        fuse_given: options.fuse.is_some() || options.demo,
        layering: options.layering.clone().or_else(|| match options.demo {
            true => None,
            false => crumpet_fetch_install::needs::layering_here(),
        }),
        fuse_staged: std::sync::atomic::AtomicBool::new(false),
        fuse_just_staged: std::sync::atomic::AtomicBool::new(false),
        restart: options.restart.clone().unwrap_or_else(|| Arc::new(restart_device)),
        // The real system is asked only by a real start: a demo, a preview of another
        // device or a test holds nothing on.
        awake: options.awake.clone().unwrap_or_else(|| {
            match !options.demo && options.platform.is_none() && options.dirs.is_none() {
                true => crate::power::real(),
                false => Arc::new(|_| {}),
            }
        }),
        kept_awake: std::sync::atomic::AtomicBool::new(false),
        notifier: options.notifier.clone().unwrap_or_else(|| {
            let real = !options.demo && options.platform.is_none() && options.dirs.is_none();
            Arc::new(move |title: &str, body: &str| {
                if real {
                    install::notify(title, body);
                }
            })
        }),
        fetching_packs: std::sync::atomic::AtomicBool::new(false),
        translator: crate::translate::Translator::new(packs_folder),
        reviews: Mutex::new(Vec::new()),
        in_tray: std::sync::atomic::AtomicBool::new(false),
        offered: std::sync::atomic::AtomicBool::new(false),
        notified: Mutex::new(String::new()),
        needed: Mutex::new(None),
        videos: Mutex::new(Vec::new()),
        safety_own: Mutex::new(Vec::new()),
        lacks_fuse: std::sync::atomic::AtomicBool::new(false),
        steam: std::sync::RwLock::new(None),
        steam_generation: AtomicU64::new(0),
        gog: std::sync::RwLock::new(None),
        gog_generation: AtomicU64::new(0),
        gog_access: Mutex::new(None),
        gog_renewing: Mutex::new(()),
        fav_prices: Mutex::new(HashMap::new()),
        prices_asked: Mutex::new(None),
        asking_prices: std::sync::atomic::AtomicBool::new(false),
        gog_wishlist_asked: Mutex::new(None),
        gog_clients: Mutex::new(HashMap::new()),
        gog_game_keys: Mutex::new(HashMap::new()),
        galaxy: Mutex::new(Default::default()),
        gog_playtime: Mutex::new(Default::default()),
        extras_shown: Mutex::new(Vec::new()),
        extras_fetching: Mutex::new(Default::default()),
        saves_locks: Mutex::new(HashMap::new()),
        playing: Mutex::new(Default::default()),
        key_refused: AtomicBool::new(false),
        store_played: Mutex::new(HashMap::new()),
        gog_titles: Mutex::new(Vec::new()),
        yours_listed: Mutex::new(HashMap::new()),
        side_by_side: Mutex::new(None),
        side_by_side_tried: Mutex::new(HashSet::new()),
        side_by_side_busy: AtomicBool::new(false),
        home_news: Mutex::new(Vec::new()),
        home_news_for: std::sync::atomic::AtomicUsize::new(0),
        home_review: Mutex::new(None),
        home_review_tried: Mutex::new(HashSet::new()),
        home_review_busy: AtomicBool::new(false),
        room: Mutex::new(None),
        room_measured_for: std::sync::atomic::AtomicUsize::new(0),
        top_this_week: Mutex::new(Vec::new()),
        top_asked: AtomicBool::new(false),
        review_places: Mutex::new(Vec::new()),
        review_ratings: Mutex::new(Vec::new()),
        review_mark: Mutex::new((String::new(), String::new())),
        elsewhere: std::sync::RwLock::new(Elsewhere::default()),
        aur: Mutex::default(),
        aur_queue: Mutex::default(),
        restart_to_ask: Mutex::default(),
        watching_downloads: std::sync::atomic::AtomicBool::new(false),
        program_confirmed: Mutex::new(None),
        ended: Mutex::new(std::collections::VecDeque::new()),
        leftovers: Mutex::new(Vec::new()),
        guard: Mutex::new(None),
        change_accepted: Mutex::new(None),
        recipe_pieces: Mutex::new(None),
        restart_when_idle: std::sync::atomic::AtomicBool::new(false),
        torrents: own_torrent_client(pretend, &torrent_folders, torrent_share),
        late_results: Mutex::default(),
        plugins_asked: std::sync::atomic::AtomicUsize::new(0),
        search_hidden: std::sync::atomic::AtomicUsize::new(0),
        search_said: Mutex::new((None, None, false)),
        heard: options.heard.clone(),
        #[cfg(not(target_os = "android"))]
        player: std::sync::OnceLock::new(),
        silent: options.inline || options.screenshot.is_some(),
        browser: options.browser.clone().unwrap_or_else(|| Arc::new(install::open_url)),
        picker: options.picker.clone().unwrap_or_else(|| Arc::new(system_picker)),
        self_new: Mutex::new(None),
        launch_waiting: AtomicBool::new(false),
        fetched: Mutex::new(None),
        pending: Mutex::new(None),
        known_adult: Mutex::new(HashSet::new()),
        new_pin: Mutex::new(None),
        pin_misses: Mutex::new((0, None)),
        adult_unlocked: std::sync::atomic::AtomicBool::new(false),
        install_cleared: Mutex::new(None),
    });
    let _ = app.me.set(Arc::downgrade(&app));
    // The store's own picture, kept under its own app's name before anything is drawn.
    if let Some(own) = &app.store_app {
        let picture = own_icon();
        OWN_PICTURE.with(|kept| *kept.borrow_mut() = Some((crumpet_fetch::icons::app_key(own), picture)));
    }
    app.note_self(&ui);
    app.say_how_settings_opened(&ui, &opened);
    app.scan_installed(&ui);
    *app.steam.write().unwrap() = app.state().shared.steam;
    *app.gog.write().unwrap() = app.state().shared.gog;
    app.share_gog_library();
    app.name_gog_games();
    // What was played while GOG could not be told, or as the store was last closed.
    app.tell_gog_playtime();
    app.read_steam_playtime();
    app.settle_owed_revoke(&ui);
    app.apply_menu_entry(&ui);
    app.show_system(&ui, 0, "");
    // (Not under test: a test has no window that is drawn.)
    if !options.inline {
        app.watch_drawing(&ui);
    }

    // The TV interface is designed dark; elsewhere the saved preference applies.
    let theme = options.theme.clone().unwrap_or_else(|| app.state().settings.theme);
    ui.global::<Theme>().set_mode(if shell == Shell::Tv { 2 } else { theme_mode(&theme) });
    app.refresh(&ui);
    // A sign-in read from the settings file moves into the keyring now, not at some
    // later save: what Settings says of where sign-ins are kept is then true.
    if app.keeper.moving() {
        app.update_state(&ui, |_| {});
    }
    app.refresh_settings(&ui);
    app.load_pictures(&ui);
    app.load_collections(&ui);
    // Read the system's package databases in the background: it can take a moment on a
    // large distribution, and the first search should not be the one to pay for it.
    app.job(
        |app| app.catalog().system_repositories(),
        |_app, ui, repositories| {
            if repositories.is_empty() {
                return;
            }
            let store = ui.global::<Store>();
            let mut facts: Vec<Fact> = store.get_facts().iter().collect();
            facts.push(Fact { name: l("System repositories"), value: repositories.join(", ").into() });
            store.set_facts(ModelRc::new(VecModel::from(facts)));
        },
    );
    if let Some(theme) = &options.theme {
        store.set_theme_mode(theme_mode(theme));
    }

    // Each handler looks the window up again: callbacks must not keep it alive.
    macro_rules! on {
        ($setter:ident, |$app:ident, $ui:ident $(, $arg:ident)*| $body:block) => {
            store.$setter({
                let $app = app.clone();
                move |$($arg),*| {
                    if let Some($ui) = $app.ui.upgrade() {
                        let $ui = &$ui;
                        $body
                    }
                }
            });
        };
    }
    on!(on_search, |app, ui, query| { app.search(ui, &query) });
    on!(on_leave_search, |app, ui| { app.leave_search(ui) });
    on!(on_set_language, |app, ui, code| { app.set_language(ui, &code) });
    on!(on_next_language, |app, ui| { app.next_language(ui) });
    on!(on_set_country, |app, ui, code| { app.set_country(ui, &code) });
    on!(on_step_country, |app, ui, forward| { app.step_country(ui, forward) });
    // (The phone is not offered unasked: see `osk::Kind::Phone`.)
    on!(on_osk_open, |app, ui| { app.open_osk(ui) });
    on!(on_osk_phone, |app, ui| { app.offer_handoff(ui) });
    on!(on_osk_phone_stop, |app, ui| { app.stop_handoff(ui) });
    on!(on_osk_closed, |app, ui| { app.stop_handoff(ui) });
    on!(on_osk_move, |app, ui, dir| {
        if let Some(dir) = osk::Dir::from(dir) {
            app.osk.lock().unwrap().step(dir);
            ui.global::<Store>().set_osk_at(app.osk.lock().unwrap().flat() as i32);
        }
    });
    on!(on_osk_erase, |app, ui| { app.osk_erase(ui) });
    // A letter from a real keyboard while the on-screen one is up: typed as it is,
    // and the highlight goes to "search", so Enter then searches.
    on!(on_osk_type, |app, ui, text| {
        app.osk_add(ui, &text);
        app.osk.lock().unwrap().point_to(osk::Kind::Submit);
        ui.global::<Store>().set_osk_at(app.osk.lock().unwrap().flat() as i32);
    });
    on!(on_password_submit, |app, ui| { app.answer_password(ui, true) });
    on!(on_password_cancel, |app, ui| { app.answer_password(ui, false) });
    // The system wants its password: asked for here, on the screen, and waited for.
    if let Some(asking) = &app.asking {
        asking.on_tv(shell == Shell::Tv);
        let asker = app.clone();
        asking.serve(move |again| {
            let (reply, answer) = std::sync::mpsc::channel();
            let app = asker.clone();
            slint::invoke_from_event_loop(move || match app.ui.upgrade() {
                Some(ui) => app.show_password(&ui, again, reply),
                None => drop(reply),
            })
            .ok()?;
            answer.recv().ok().flatten()
        });
    }
    for tapped in [false, true] {
        let app = app.clone();
        let press = move |at: i32| {
            let Some(ui) = app.ui.upgrade() else { return false };
            if tapped {
                app.osk.lock().unwrap().point_at(at.max(0) as usize);
                ui.global::<Store>().set_osk_at(app.osk.lock().unwrap().flat() as i32);
            }
            app.osk_press(&ui)
        };
        match tapped {
            false => store.on_osk_press(move || press(0)),
            true => store.on_osk_tap(press),
        }
    }
    on!(on_open, |app, ui, id| { app.open(ui, &id) });
    on!(on_switch_source, |app, ui, id| { app.switch_source(ui, &id) });
    on!(on_close_details, |app, ui| { app.close_details(ui) });
    on!(on_retry_details, |app, ui| {
        let id = app.current.lock().unwrap().id.clone();
        if !id.is_empty() {
            app.open(ui, &id);
        }
    });
    on!(on_select_version, |app, ui, index| { app.select_version(ui, index) });
    on!(on_install, |app, ui, index| { app.install(ui, index) });
    // Whether a version is an update, as the store's own check decides it.
    ui.global::<Store>().on_picture_at(|id, given, size, _| crate::pictures::picture_drawn(&id, given, size));
    // Larger pictures are decoded off this thread, where there is another to do it on.
    if !app.inline {
        let (decoding, weak) = (app.clone(), ui.as_weak());
        crate::pictures::decode_with(Some(Box::new(move || {
            if weak.upgrade().is_some() {
                decoding.decode_wanted();
            }
        })));
    } else {
        crate::pictures::decode_with(None);
    }
    ui.global::<Store>().on_newer(|id, offered, installed| match AppId::parse(&id) {
        Some(id) => crumpet_fetch::version::offers_newer(id.source, &offered, &installed),
        None => crumpet_fetch::version::is_newer(&offered, &installed),
    });
    on!(on_cancel_install, |app, ui| {
        let _ = ui;
        let started = *app.install_started.lock().unwrap();
        if !started.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(1)) {
            // The Cancel pressed is the one of what this page is fetching.
            let hidden = ui.global::<Store>().get_install_index() >= crate::cards::HIDDEN_BASE;
            // The system's package manager at work: stopped half way it can leave
            // packages half put in place, and a system that does not start. It is
            // let finish (Crumpet Fetch would not stop it either), and that is said.
            if !hidden && app.install_changes_system.load(Ordering::SeqCst) {
                let why = "It will finish first: stopping the system's package manager half way could leave the system broken.";
                return app.toast(ui, why, false);
            }
            let flag = if hidden { &app.cancel_hidden } else { &app.cancel_install };
            flag.lock().unwrap().store(true, Ordering::SeqCst);
        }
    });
    // The log on the page, written into the downloads folder.
    on!(on_save_install_log, |app, ui| {
        app.save_install_log(ui);
    });
    // Pause the install under way: stopped as a cancel is, what has come kept.
    on!(on_pause_install, |app, ui| {
        let _ = ui;
        if app.installing.lock().unwrap().is_some() {
            app.pausing.store(true, Ordering::SeqCst);
            app.cancel_install.lock().unwrap().store(true, Ordering::SeqCst);
        }
    });
    on!(on_resume_install, |app, ui, id| { app.resume_install(ui, &id) });
    on!(on_discard_paused, |app, ui, id| { app.discard_paused(ui, &id) });
    on!(on_install_favourites, |app, ui| { app.install_favourites(ui) });
    on!(on_check_updates, |app, ui| { app.check_updates(ui, true) });
    on!(on_update_app, |app, ui, id| { app.update_app(ui, &id) });
    on!(on_update_all, |app, ui| { app.update_all(ui) });
    on!(on_update_everything, |app, ui| { app.update_everything(ui) });
    on!(on_find_apps, |app, ui| { app.find_apps(ui) });
    on!(on_remove_from_library, |app, ui, id| { app.remove_from_library(ui, &id) });
    on!(on_skip_update, |app, ui, id| { app.skip_update(ui, &id) });
    on!(on_toggle_hold, |app, ui| { app.toggle_hold(ui) });
    on!(on_toggle_favourite, |app, ui| { app.toggle_favourite(ui) });
    on!(on_launch, |app, ui| { app.launch(ui) });
    on!(on_play_video, |app, ui, index| { app.play_video(ui, index) });
    on!(on_stop_video, |app, ui| { app.stop_video(ui) });
    on!(on_add_torrent_plugin, |app, ui, from| { app.request_setting(ui, Change::AddPlugin(from.into())) });
    on!(on_set_torrent_client, |app, ui, which| { app.set_torrent_client(ui, which) });
    on!(on_open_system_log, |app, ui| { app.open_system_log(ui) });
    on!(on_open_system_logs, |app, ui| { app.open_system_logs(ui) });
    on!(on_connect_indexers, |app, ui, address, key| {
        app.request_setting(ui, Change::ConnectIndexers(address.into(), key.into()))
    });
    on!(on_set_archive_search, |app, ui, on, unstated| {
        app.request_setting(ui, Change::ArchiveSearch(on, unstated))
    });
    on!(on_set_torrent_share, |app, ui, share| { app.set_torrent_share(ui, share) });
    on!(on_show_torrent_files, |app, ui| { app.show_torrent_files(ui) });
    on!(on_show_download_files, |app, ui, place| { app.show_download_files(ui, &place) });
    on!(on_forget_download, |app, ui, id| { app.forget_download(ui, &id) });
    on!(on_connect_qbittorrent, |app, ui, address, name, password| {
        app.request_setting(ui, Change::ConnectQbittorrent(address.into(), name.into(), password.into()))
    });
    on!(on_remove_torrent_plugin, |app, ui, name| { app.remove_torrent_plugin(ui, &name) });
    on!(on_connect_steam, |app, ui| {
        app.close_details(ui);
        let store = ui.global::<Store>();
        store.set_settings_section(4);
        store.set_page(3);
    });
    #[cfg(not(target_os = "android"))]
    {
        on!(on_toggle_video, |app, ui| { app.toggle_video(ui) });
        on!(on_seek_video, |app, ui, to| { app.seek_video(ui, to) });
        on!(on_skip_video, |app, ui, seconds| { app.skip_video(ui, seconds) });
        on!(on_set_video_volume, |app, ui, volume| { app.set_video_volume(ui, volume) });
    }
    on!(on_download_hidden, |app, ui, index| { app.download_hidden(ui, index) });
    on!(on_set_theme, |app, ui, mode| {
        let name = ["system", "light", "dark"].get(mode as usize).copied().unwrap_or("system");
        app.update_state(ui, |state| state.settings.theme = name.to_string());
        if ui.global::<Store>().get_shell() != Shell::Tv {
            ui.global::<Theme>().set_mode(theme_mode(name));
        }
        app.refresh_settings(ui);
    });
    on!(on_set_prereleases, |app, ui, enabled| {
        app.update_state(ui, |state| state.settings.include_prereleases = enabled);
        app.rebuild_catalog();
        app.refresh_settings(ui);
    });
    on!(on_set_openh264, |app, ui, on| {
        app.update_state(ui, |state| state.settings.no_openh264 = !on);
        app.refresh_settings(ui);
    });
    on!(on_set_ratings, |app, ui, enabled| {
        app.update_state(ui, |state| state.settings.hide_ratings = !enabled);
        if enabled {
            app.load_ratings(ui);
        } else {
            app.catalog().drop_ratings();
            app.refresh(ui);
        }
        app.refresh_settings(ui);
    });
    // 0 only when Crumpet Store opens, then every hour, 4 hours, day.
    on!(on_set_check_every, |app, ui, choice| {
        let hours = [0, 1, 4, 24][choice.clamp(0, 3) as usize];
        app.update_state(ui, |state| state.settings.check_every_hours = Some(hours));
        app.refresh_settings(ui);
    });
    on!(on_set_app_auto_update, |app, ui, choice| { app.set_app_auto_update(ui, choice) });
    on!(on_set_check_on_start, |app, ui, enabled| {
        app.update_state(ui, |state| state.settings.skip_update_check_on_start = !enabled);
        app.refresh_settings(ui);
    });
    on!(on_open_downloads, |app, ui| {
        let folder = app.downloads_folder();
        let result = std::fs::create_dir_all(&folder).map_err(Error::from).and_then(|_| (app.opener)(&folder));
        if let Err(e) = result {
            app.toast(ui, &format!("Couldn't open the downloads folder: {e}"), true);
        }
    });
    on!(on_github_signin, |app, ui| { app.github_signin(ui) });
    on!(on_find_keyring, |app, ui| { app.find_keyring(ui) });
    on!(on_github_cancel, |app, ui| { app.github_cancel(ui) });
    on!(on_same_search, |app, ui, words| { app.same_search(ui, words.as_str()) });
    on!(on_same_pick, |app, ui, id| { app.same_pick(ui, id.as_str()) });
    on!(on_same_send, |app, ui| { app.same_send(ui) });
    on!(on_same_allow, |app, ui| { app.same_allow(ui) });
    on!(on_choose_recipe, |app, ui, id| { app.choose_recipe(ui, id.as_str()) });
    on!(on_vote, |app, ui, works| { app.vote(ui, works) });
    on!(on_steam_signin, |app, ui| { app.steam_signin(ui) });
    on!(on_check_store_update, |app, ui| { app.check_store_update_now(ui) });
    on!(on_steam_signin_qr, |app, ui| { app.steam_signin_qr(ui) });
    on!(on_steam_cancel, |app, ui| { app.steam_cancel(ui) });
    on!(on_steam_signout, |app, ui| { app.steam_signout(ui) });
    on!(on_gog_signin, |app, ui| { app.gog_signin(ui) });
    on!(on_gog_signin_phone, |app, ui| { app.gog_signin_phone(ui) });
    on!(on_cloud_saves_look, |app, ui| {
        let id = ui.global::<Store>().get_app().id.to_string();
        app.cloud_saves(ui, &id, None)
    });
    on!(on_cloud_saves_sync, |app, ui, keep| {
        use crumpet_fetch_install::gog_saves::Keep;
        let id = ui.global::<Store>().get_app().id.to_string();
        let keep = match keep {
            1 => Keep::ThisDevice,
            2 => Keep::TheCloud,
            _ => Keep::Ask,
        };
        app.cloud_saves(ui, &id, Some(keep))
    });
    on!(on_steam_key_answer, |app, ui, answer| { app.steam_key_answer(ui, answer) });
    on!(on_gog_cancel, |app, ui| { app.gog_cancel(ui) });
    on!(on_gog_signout, |app, ui| { app.gog_signout(ui) });
    on!(on_toggle_review_place, |app, ui, id| { app.toggle_review_place(ui, &id) });
    on!(on_pick_review_store, |app, ui, id| { app.pick_review_store(ui, &id) });
    on!(on_more_reviews, |app, ui| { app.more_reviews(ui) });
    on!(on_send_review, |app, ui, stars, title, text, name| {
        let draft = crumpet_fetch::reviewing::Draft {
            stars: stars.clamp(0, 5) as u8,
            title: title.to_string(),
            text: text.to_string(),
            name: name.to_string(),
        };
        app.send_review(ui, draft)
    });
    on!(on_save_token, |app, ui, token| {
        let token = token.trim().to_string();
        let cleared = token.is_empty();
        // A token typed in may write or may not: Crumpet Store asks before it counts on it.
        app.update_state(ui, |state| {
            state.sign_ins.github_token = token;
            state.settings.github_writes = false;
        });
        app.rebuild_catalog();
        app.refresh_settings(ui);
        app.toast(ui, if cleared { "Signed out of GitHub" } else { "Token saved on this device" }, false);
    });
    on!(on_clear_cache, |app, ui| {
        // Only the store's own cache folders, never a path from outside.
        let result = ["http", "icons"].iter().try_for_each(|name| {
            let folder = app.dirs.cache.join(name);
            if folder.exists() {
                std::fs::remove_dir_all(&folder)
            } else {
                Ok(())
            }
        });
        match result {
            Ok(()) => app.toast(ui, "Cached catalog data cleared", false),
            Err(e) => app.toast(ui, &format!("Couldn't clear the cache: {e}"), true),
        }
    });
    on!(on_clear_recent, |app, ui| {
        app.update_state(ui, |state| state.recent_searches.clear());
        app.refresh(ui);
    });
    on!(on_open_url, |app, ui, url| { app.open_address(ui, &url) });
    on!(on_open_licences, |app, ui| { app.open_licences(ui) });
    on!(on_set_in_menu, |app, ui, shown| {
        app.update_state(ui, |state| state.settings.hide_from_menu = !shown);
        app.apply_menu_entry(ui);
        app.refresh_settings(ui);
    });
    on!(on_set_reduce_motion, |app, ui, on| {
        app.update_state(ui, |state| state.settings.reduce_motion = on);
        app.refresh_settings(ui);
    });
    on!(on_play, |app, _ui, kind| {
        if let Some(sound) = sound::Sound::from_number(kind) {
            app.play(sound);
        }
    });
    on!(on_set_wishlists, |app, ui, on| {
        app.update_state(ui, |state| state.settings.leave_wishlists = !on);
        app.refresh_settings(ui);
        // Switched on: GOG's wishlist is looked at now (Steam's comes at its next look).
        if on {
            app.look_at_wishlists_now();
        }
    });
    on!(on_set_gog_playtime, |app, ui, on| {
        app.update_state(ui, |state| state.settings.leave_gog_playtime = !on);
        // Switched off: nothing more is told, not even what was waiting.
        if !on {
            app.forget_gog_playtime();
        }
        app.refresh_settings(ui);
    });
    on!(on_set_gog_galaxy, |app, ui, on| {
        app.update_state(ui, |state| state.settings.leave_galaxy = !on);
        // Switched off: a Comet already running is left to end with its game.
        app.refresh_settings(ui);
    });
    on!(on_download_extra, |app, ui, index| { app.download_extra(ui, index) });
    on!(on_set_gamepad, |app, ui, on| {
        app.update_state(ui, |state| state.settings.ignore_gamepad = !on);
        app.refresh_settings(ui);
    });
    on!(on_translate_review, |app, ui, index| { app.translate_review(ui, index) });
    on!(on_remove_language_packs, |app, ui| { app.remove_language_packs(ui) });
    on!(on_set_sounds, |app, ui, on| {
        app.update_state(ui, |state| state.settings.mute_sounds = !on);
        app.refresh_settings(ui);
        // Switching them on is heard at once; switching them off, of course, is not.
        app.play(sound::Sound::Toggle);
    });
    on!(on_add_own_source, |app, ui, url| { app.request_setting(ui, Change::AddOwnSource(url.into())) });
    on!(on_remove_own_source, |app, ui, url| { app.remove_own_source(ui, &url) });
    on!(on_choose_downloads, |app, ui| { app.choose_downloads(ui) });
    on!(on_set_downloads, |app, ui, path| { app.set_downloads(ui, &path) });
    on!(on_clear_activity, |app, ui| { app.clear_activity(ui) });
    on!(on_save_app_list, |app, ui| { app.save_app_list(ui) });
    on!(on_measure_storage, |app, ui| { app.measure_storage(ui) });
    on!(on_remove_leftovers, |app, ui| { app.remove_leftovers(ui) });
    on!(on_bring_in_app_list, |app, ui| { app.bring_in_app_list(ui) });
    on!(on_set_sync_folder, |app, ui, folder| { app.set_sync_folder(ui, &folder) });
    on!(on_set_ask_where, |app, ui, on| {
        app.update_state(ui, |state| state.settings.ask_where = on);
        app.refresh_settings(ui);
    });
    on!(on_set_prefer_kind, |app, ui, kind| {
        let kind = crumpet_fetch::compat::Prefer::from_number(kind);
        app.update_state(ui, |state| state.settings.prefer_kind = kind.name().to_string());
        // Which file is offered first depends on it: build the catalog again.
        app.rebuild_catalog();
        app.refresh_settings(ui);
        app.refresh(ui);
    });
    on!(on_set_close_to_tray, |app, ui, on| {
        // Chosen here, it is not asked again when the window is closed.
        app.choose_on_close(ui, on);
    });
    on!(on_browse_category, |app, ui, name| { app.browse_category(ui, &name, false) });
    on!(on_row_seen, |app, ui, title| {
        if app.seen_rows.lock().unwrap().insert(title.to_string()) {
            app.load_pictures(ui);
        }
        // The last row has come into view: what would be shown after it is fetched now.
        // (Of the home page itself: a search's rows, or a category opened in full, may
        // bear the same name and are not its end.)
        let store = ui.global::<Store>();
        let home =
            store.get_results().row_count() == 0 && !store.get_searching() && app.browsing.lock().unwrap().is_none();
        // A TV's page is its own rows, which do not end as the desk's do (the desk's
        // last, where the apps come from, is not a row there at all): its end is
        // its own last row, the band that closes the page not counted.
        let last = if store.get_shell() == Shell::Tv {
            let rows = store.get_tv_rows();
            rows.iter().filter(|row| row.look != 12).last().map(|row| row.title)
        } else {
            let sections = store.get_sections();
            sections.row_data(sections.row_count().saturating_sub(1)).map(|row| row.title)
        };
        if home && app.collections_in.load(Ordering::SeqCst) && last.is_some_and(|last| last == title) {
            app.load_later_collections(ui);
        }
    });
    on!(on_home_refresh, |app, ui| { app.home_refresh(ui) });
    on!(on_set_auto_update, |app, ui, on| { app.request_setting(ui, Change::AutoUpdate(on)) });
    on!(on_set_windows_apps, |app, ui, on| {
        if !app.real_device {
            return;
        }
        app.update_state(ui, |state| state.settings.hide_windows_apps = !on);
        app.platform.write().unwrap().offer_windows(on);
        // What can be installed here has changed: a new catalog, and the search made again.
        app.rebuild_catalog();
        app.refresh_settings(ui);
        app.refresh(ui);
        let query = ui.global::<Store>().get_query().to_string();
        if ui.global::<Store>().get_page() == 1 && !query.trim().is_empty() {
            app.search(ui, &query);
        }
    });
    on!(on_set_windows_proton, |app, ui, which| {
        app.change_windows(ui, None, |choices| {
            choices.proton = if which == 1 {
                crumpet_fetch_install::winrun::Proton::Ge
            } else {
                crumpet_fetch_install::winrun::Proton::Unset
            };
        });
    });
    on!(on_set_windows_overlay, |app, ui, on| {
        app.change_windows(ui, None, |choices| choices.overlay = on.then_some(true));
    });
    on!(on_set_windows_gamemode, |app, ui, on| {
        app.change_windows(ui, None, |choices| choices.gamemode = on.then_some(true));
    });
    on!(on_set_windows_app, |app, ui, id, proton, overlay| {
        use crumpet_fetch_install::winrun::Proton;
        app.change_windows(ui, Some(&id), |choices| {
            choices.proton = match proton {
                1 => Proton::Standard,
                2 => Proton::Ge,
                _ => Proton::Unset,
            };
            choices.overlay = match overlay {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            };
        });
    });
    on!(on_open_windows_tool, |app, ui, id| {
        let opened = app
            .windows_folder(&id)
            .ok_or_else(|| Error::Unsupported("That Windows app is not installed.".to_string()))
            .and_then(|folder| crumpet_fetch_install::winrun::open_tool(&app.dirs, &folder, "winecfg"));
        match opened {
            Ok(()) => app.toast(ui, "Opening its Windows settings…", false),
            Err(e) => app.toast(ui, &e.to_string(), true),
        }
    });
    on!(on_open_windows_folder, |app, ui, id| {
        let opened = app
            .windows_folder(&id)
            .ok_or_else(|| Error::Unsupported("That Windows app is not installed.".to_string()))
            .and_then(|folder| (app.opener)(&folder.join("prefix").join("drive_c")));
        if let Err(e) = opened {
            app.toast(ui, &e.to_string(), true);
        }
    });
    on!(on_set_show_everything, |app, ui, on| {
        app.update_state(ui, |state| state.settings.show_everything = on);
        // What a search finds depends on it: a new catalog, and the search made again.
        app.rebuild_catalog();
        app.refresh_settings(ui);
        let query = ui.global::<Store>().get_query().to_string();
        if ui.global::<Store>().get_page() == 1 && !query.trim().is_empty() {
            app.search(ui, &query);
        }
    });
    on!(on_set_essentials, |app, ui, on| {
        app.update_state(ui, |state| state.settings.hide_essentials = !on);
        // What is recommended depends on it: build the catalog again and redraw.
        app.rebuild_catalog();
        app.collections.lock().unwrap().clear();
        app.load_collections(ui);
        app.refresh_settings(ui);
        app.refresh(ui);
    });
    on!(on_set_family_mode, |app, ui, on| { app.request_setting(ui, Change::FamilyMode(on)) });
    on!(on_set_family_age, |app, ui, age| { app.request_setting(ui, Change::FamilyAge(age.clamp(0, 18) as u8)) });
    on!(on_set_adult_on_home, |app, ui, on| { app.request_setting(ui, Change::AdultOnHome(on)) });
    on!(on_set_adult_uncovered, |app, ui, on| { app.request_setting(ui, Change::AdultUncovered(on)) });
    on!(on_set_pin_for_installs, |app, ui, on| { app.request_setting(ui, Change::PinForInstalls(on)) });
    on!(on_set_pin, |app, ui| { app.request_setting(ui, Change::SetPin) });
    on!(on_remove_pin, |app, ui| { app.request_setting(ui, Change::RemovePin) });
    on!(on_gate_answer, |app, ui, yes| { app.gate_answer(ui, yes) });
    on!(on_gate_pin, |app, ui, entry| { app.gate_pin(ui, &entry) });
    on!(on_gate_cancel, |app, ui| { app.gate_cancel(ui) });
    on!(on_set_source, |app, ui, name, on| { app.request_setting(ui, Change::Source(name.into(), on)) });
    on!(on_filter_results, |app, ui, name| {
        *app.result_filter.lock().unwrap() = source_named(name.as_str());
        app.refresh(ui);
    });
    on!(on_filter_kind, |app, ui, key| {
        *app.kind_filter.lock().unwrap() = crumpet_fetch::categories::by_key(key.as_str()).map(|category| category.key);
        app.refresh(ui);
    });
    on!(on_order_results, |app, ui, order| {
        app.result_refine.lock().unwrap().0 = order;
        app.refresh(ui);
    });
    on!(on_set_free_only, |app, ui, on| {
        app.result_refine.lock().unwrap().1 = on;
        app.refresh(ui);
    });
    on!(on_browse_source, |app, ui, name| { app.browse_source(ui, name.as_str()) });
    on!(on_set_interface, |app, ui, mode| { app.set_interface(ui, mode) });
    on!(on_answer_tv, |app, ui, yes| {
        if yes {
            app.set_interface(ui, 2);
        } else {
            app.update_state(ui, |state| state.settings.asked_about_tv = true);
            ui.global::<Store>().set_ask_tv(false);
        }
    });
    on!(on_system_check, |app, ui| { app.check_system(ui, true) });
    on!(on_system_update, |app, ui| { app.update_system(ui) });
    on!(on_firmware_update, |app, ui| { app.update_firmware(ui) });
    on!(on_system_repair_now, |app, ui| { app.repair_system(ui) });
    on!(on_system_restart_now, |app, ui| { app.ask_restart_for_updates(ui) });
    on!(on_system_handoff_open, |app, ui| {
        if let Some(handoff) = &app.system.handoff {
            if let Err(e) = (app.opener)(std::path::Path::new(handoff.target)) {
                app.toast(ui, &e.to_string(), true);
            }
        }
    });
    on!(on_dismiss_welcome, |app, ui| {
        app.update_state(ui, |state| state.settings.welcomed = true);
        app.refresh_settings(ui);
    });
    on!(on_view_store_update, |app, ui| {
        // The store's own page is an app page like any other: same files, same checks.
        if let Some(id) = app.store_app.clone() {
            app.open(ui, &id.to_string());
        }
    });
    on!(on_dismiss_toast, |app, ui| {
        let _ = &app;
        ui.global::<Store>().set_toast(SharedString::new());
    });

    if let Some(page) = options.page {
        store.set_page(page);
    }
    Ok((ui, app))
}

/// Translate what a TV remote sends into keys the interface understands.
///
/// Slint passes on the keys of a keyboard, but drops the "Back" key that remotes and
/// media keyboards send, so pressing it did nothing. Here it becomes Escape, which every
/// page already treats as "back". "Select" becomes Return. In the TV layout the right
/// and "back" mouse buttons do the same, because air-mouse remotes send those for Back.
#[cfg(not(target_os = "android"))]
pub(crate) fn translate_remote_keys(ui: &AppWindow, app: &Arc<App>) {
    use slint::platform::{Key, WindowEvent};
    use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent as Raw};
    use slint::winit_030::winit::keyboard::{Key as RawKey, NamedKey};
    use slint::winit_030::{EventResult, WinitWindowAccessor};
    let weak = ui.as_weak();
    let app = Arc::downgrade(app);
    ui.window().on_winit_window_event(move |window, event| {
        let on_tv = || weak.upgrade().is_some_and(|ui| ui.get_effective() == Shell::Tv);
        // Keep up with the serials of presses, which leave to bring another window
        // forward is asked with (activation.rs).
        #[cfg(target_os = "linux")]
        if matches!(event, Raw::KeyboardInput { .. } | Raw::MouseInput { .. } | Raw::Focused(true)) {
            if let Some(ui) = weak.upgrade() {
                wayland_activation(&ui, |activation| activation.listen());
            }
        }
        // Leave to bring another window to the front has arrived: start what waited for it.
        if let Raw::ActivationTokenDone { token, .. } = event {
            if let (Some(app), Some(ui)) = (app.upgrade(), weak.upgrade()) {
                app.launch_granted(&ui, Some(token.clone().into_raw()));
            }
            return EventResult::Propagate;
        }
        let (key, state) = match event {
            Raw::KeyboardInput { event, .. } => match &event.logical_key {
                RawKey::Named(NamedKey::BrowserBack | NamedKey::GoBack) => (Key::Escape, event.state),
                RawKey::Named(NamedKey::Select | NamedKey::Accept) => (Key::Return, event.state),
                _ => return EventResult::Propagate,
            },
            Raw::MouseInput { button: MouseButton::Right | MouseButton::Back, state, .. } if on_tv() => {
                (Key::Escape, *state)
            }
            _ => return EventResult::Propagate,
        };
        let text: SharedString = key.into();
        window.dispatch_event(match state {
            ElementState::Pressed => WindowEvent::KeyPressed { text },
            ElementState::Released => WindowEvent::KeyReleased { text },
        });
        EventResult::PreventDefault
    });
}

/// Crumpet Store's own torrent client: the real one, which fetches into the person's
/// downloads folder, or one that fetches nothing for a demo or a preview of
/// another device. There is none on Android. [Not built there yet.]
fn own_torrent_client(
    pretend: bool,
    folders: &(std::path::PathBuf, std::path::PathBuf),
    share: bool,
) -> Option<Arc<dyn crumpet_fetch::torrent::Client>> {
    if pretend {
        return Some(Arc::new(crumpet_fetch::demo::PretendTorrents::default()));
    }
    #[cfg(not(target_os = "android"))]
    {
        use crumpet_fetch::torrent::Client;
        let client = Arc::new(crumpet_fetch_install::torrent_client::Own::new(&folders.0, &folders.1));
        client.share_when_done(share);
        // What was being fetched when Crumpet Store was last closed goes on, apart from
        // the window opening: where there was nothing, nothing is started.
        let resumed = client.clone();
        std::thread::spawn(move || resumed.resume());
        Some(client)
    }
    #[cfg(target_os = "android")]
    {
        let _ = (folders, share);
        None
    }
}
