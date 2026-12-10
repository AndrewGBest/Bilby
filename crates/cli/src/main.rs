//! `crumpet-fetch`: the store without a window. Useful on servers, in scripts, and for checking
//! what the compatibility engine thinks of a release.

use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::install::{self, Dirs};
use crumpet_fetch::model::{human_count, human_size, AppId, SourceKind};
use crumpet_fetch::platform::PRESETS;
use crumpet_fetch::state::{now_unix, InstalledApp, State};
use crumpet_fetch::{Catalog, Platform};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
crumpet-fetch - an app store that only shows what runs on your device, without the window

USAGE:
    crumpet-fetch [OPTIONS] <COMMAND>

COMMANDS:
    device                 Show what was detected about this machine
    discover               List featured apps that work here
    category [name]        The kinds of app there are here, or every app of one kind
                           (a category or a kind of game), each source's list in turn
    search <words>         Search all sources; only installable apps are listed
    show <id>              Files this machine can install from an app, and why others are hidden
    install <id> [n]       Download and install option n (default 1) of an app
    library                Apps installed through the store
    updates                Check the library for newer releases
    upgrade [id]...        Install the updates the library's apps have (all, or these),
                           as the app does: not one held back, nor a version skipped
    remove <id>            Take an app out of the library, and uninstall what the store
                           put on this computer for it
    export [file]          Write the library and favourites to a file (no settings, no token)
    import <file>          Add an exported library and favourites to this device
    classify <file name>   Explain how a release file name is interpreted
    system                 Say what updates wait for the system itself (its packages, Flatpaks)
    system update          Install the system's packages and Flatpaks, through the system's
                           own tools; asks for the password as the desktop does, or
                           needs none run as root
    system firmware        Install waiting firmware through fwupd (never part of `update`)
    doctor                 Check that the sources answer and that every featured app
                           really has something for this machine
    recipe check <file>... Follow recipes against the real websites and say what was found
    recipe share <file>    Check a recipe and print the address that sends it to the shared list
    run-recipe check <file>...          Check run recipes (how a Windows program is set up) for form
    run-recipe index <folder> [file]    Put a folder of run recipes together as the one published list
    run-recipe from-lutris <name> [n]   Draft a run recipe from Lutris's install script of that name
    recipe index <folder> [file]
                           Put a folder of recipes together as the one list Crumpet Store fetches
    scan [folder]...       Find AppImages already on this computer and where each
                           says its updates come from

    <id> is github:owner/repo or aur:package; a repository URL works too

    A recipe says how to get an app from its maker's website (docs/RECIPES.md). One
    in the recipes folder of Crumpet Store's settings folder is used on this device.

OPTIONS:
    --as <platform>        Pretend to be another machine (see --list-platforms)
    --demo                 Use the built-in fictional catalog instead of the network
    --list-platforms       Print the platform names accepted by --as
    -V, --version          Print the version

ENVIRONMENT:
    GITHUB_TOKEN           Raises GitHub's API limit from 60 to 5,000 requests per hour
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut demo = false;
    let mut platform = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => {
                demo = true;
                args.remove(i);
            }
            "--list-platforms" => {
                println!("{}", PRESETS.join("\n"));
                return ExitCode::SUCCESS;
            }
            "--as" if i + 1 < args.len() => {
                let name = args.remove(i + 1);
                args.remove(i);
                match Platform::preset(&name) {
                    Some(p) => platform = Some(p),
                    None => {
                        eprintln!("unknown platform \"{name}\". Known: {}", PRESETS.join(", "));
                        return ExitCode::from(2);
                    }
                }
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("crumpet-fetch {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            _ => i += 1,
        }
    }
    let pretending = platform.is_some();
    let mut platform = platform.unwrap_or_else(Platform::detect);
    let dirs = Dirs::for_current_user();
    // What is kept about an unfinished download goes where only Crumpet Store writes.
    crumpet_fetch::http::keep_resume_notes_in(&dirs.cache.join("resume")); // (not shown)
    let state_path = dirs.config.join(if demo { "demo-state.json" } else { "state.json" });
    let mut saved = State::load(&state_path);
    // A sign-in the app has put in the system's keyring is read from there (read
    // only: what the command line saves is the library, never a sign-in).
    // Not asked for where the token is given another way, and not waited for long.
    if !pretending && !demo && !saved.settings.keys_id.is_empty() && std::env::var_os("GITHUB_TOKEN").is_none() {
        let vault = crumpet_fetch::secrets::open(&dirs.config, &saved.settings.keys_id);
        crumpet_fetch::secrets::Keeper::new(vault).fill(&mut saved.settings, std::time::Duration::from_secs(3));
    }
    // Windows programs, set up to run here through Proton: on the real device only.
    if !pretending && !demo {
        platform.offer_windows(!saved.settings.hide_windows_apps);
    }
    let token = std::env::var("GITHUB_TOKEN").ok().or(Some(saved.settings.github_token.clone()));
    // Prices are those of the country in the settings, else the one the system is set to.
    let country = crumpet_fetch::region::country(&saved.settings.country)
        .or_else(crumpet_fetch::region::from_env)
        .unwrap_or_else(|| "US".to_string());
    let catalog =
        if demo { Catalog::demo(platform) } else { Catalog::live_in(platform, token, dirs.cache.clone(), &country) };
    let mut catalog = catalog;
    catalog.include_prereleases = saved.settings.include_prereleases;

    let result = match args.first().map(String::as_str) {
        Some("device") => {
            device(&catalog);
            Ok(())
        }
        Some("discover") => {
            discover(&catalog);
            Ok(())
        }
        Some("category") if args.len() <= 2 => {
            category(&catalog, args.get(1).map(String::as_str));
            Ok(())
        }
        Some("search") if args.len() > 1 => {
            search(&catalog, &args[1..].join(" "));
            Ok(())
        }
        Some("show") if args.len() == 2 => show(&catalog, &args[1]),
        Some("install") if args.len() >= 2 => install_cmd(&catalog, &dirs, &state_path, &args[1], args.get(2)),
        Some("system") if args.len() <= 2 && !demo => system(&catalog, args.get(1).map(String::as_str)),
        Some("doctor") => doctor(&catalog, demo),
        Some("export") if args.len() <= 2 => export(&state_path, args.get(1)),
        Some("import") if args.len() == 2 => import(&state_path, &args[1]),
        Some("library") => {
            library(&catalog, &state_path, false);
            Ok(())
        }
        Some("updates") => {
            library(&catalog, &state_path, true);
            Ok(())
        }
        Some("upgrade") => upgrade(&catalog, &dirs, &state_path, &args[1..]),
        Some("remove") if args.len() == 2 => remove(&dirs, &state_path, &args[1]),
        Some("scan") => {
            scan(&args[1..]);
            Ok(())
        }
        Some("qbittorrent") if args.len() >= 5 => qbittorrent(&catalog, &args[1..]),
        Some("torrent") if args.len() == 3 => fetch_torrent(&args[1], &args[2]),
        Some("indexers") if args.len() >= 3 => indexers(&catalog, &args[1..]),
        Some("archive") if args.len() >= 2 => {
            // crumpet-fetch archive [--unstated] <words>: what the Internet Archive search finds.
            let unstated = args[1] == "--unstated";
            let words = args[1 + usize::from(unstated)..].join(" ");
            let http = catalog.http();
            match crumpet_fetch::archive::search(http.as_ref(), &words, unstated) {
                Ok(found) => {
                    for (one, rights) in found.iter().take(12) {
                        println!("{:>14}  {:16}  {}", one.size.unwrap_or(0), rights, one.name);
                    }
                    println!("{} found", found.len());
                    Ok(())
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Some("recipe") if args.len() >= 3 && args[1] == "check" => recipe_check(&catalog, &args[2..]),
        Some("recipe") if args.len() == 3 && args[1] == "share" => recipe_share(&catalog, &args[2]),
        Some("recipe") if (3..=4).contains(&args.len()) && args[1] == "index" => recipe_index(&args[2], args.get(3)),
        Some("run-recipe") if args.len() >= 3 && args[1] == "check" => run_recipe_check(&args[2..]),
        Some("run-recipe") if (3..=4).contains(&args.len()) && args[1] == "index" => {
            run_recipe_index(&args[2], args.get(3))
        }
        Some("run-recipe") if (3..=4).contains(&args.len()) && args[1] == "from-lutris" => {
            run_recipe_from_lutris(&catalog, &args[2], args.get(3))
        }
        Some("classify") if args.len() == 2 => {
            classify(&catalog, &args[1]);
            Ok(())
        }
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn device(catalog: &Catalog) {
    println!("{}", catalog.platform.title());
    for (k, v) in catalog.platform.facts() {
        println!("  {k:<20} {v}");
    }
    let sources: Vec<_> = catalog.active_sources().iter().map(|s| s.label()).collect();
    println!("  {:<20} {}", "Sources", sources.join(", "));
}

fn discover(catalog: &Catalog) {
    for section in catalog.featured() {
        println!("{}", section.title);
        for app in section.apps {
            println!("  {:<38} {}", app.id.to_string(), app.summary);
        }
        println!();
    }
}

fn category(catalog: &Catalog, name: Option<&str>) {
    let Some(name) = name else {
        for title in catalog.categories() {
            println!("{title}");
        }
        return;
    };
    let lists = catalog.category_lists(name, 30);
    if lists.is_empty() {
        println!("Nothing here is filed under \"{name}\".");
    }
    for list in lists {
        println!("{} ({})", list.title, list.apps.len());
        for app in list.apps {
            let kinds = app.categories.iter().copied().chain(app.game_kind).collect::<Vec<_>>().join(" ");
            println!("  {:<44} {:<24} {}", app.id.to_string(), kinds, app.name);
        }
        println!();
    }
}

fn search(catalog: &Catalog, query: &str) {
    let outcome = catalog.search(query);
    for app in &outcome.apps {
        let pop = app.popularity.map(human_count).unwrap_or_default();
        println!(
            "{:<34} {:<12} {:<28} {}",
            app.id.to_string(),
            app.version.clone().unwrap_or_default(),
            app.install_label.clone().unwrap_or_default(),
            pop
        );
        if !app.summary.is_empty() {
            println!("    {}", app.summary);
        }
    }
    if outcome.apps.is_empty() {
        println!("Nothing installable on {} matches \"{query}\".", catalog.platform.title());
    }
    if outcome.hidden > 0 {
        println!("({} more matched but have no files for this machine)", outcome.hidden);
    }
    for e in outcome.errors {
        eprintln!("warning: {e}");
    }
}

fn parse_id(id: &str) -> Result<AppId, String> {
    AppId::from_user_input(id).ok_or_else(|| format!("\"{id}\" is not an app id; use github:owner/repo or aur:package"))
}

fn show(catalog: &Catalog, id: &str) -> Result<(), String> {
    let details = catalog.details(&parse_id(id)?).map_err(|e| e.to_string())?;
    let s = &details.summary;
    println!("{} by {}  ({})", s.name, s.author, s.id.source.label());
    if !s.summary.is_empty() {
        println!("{}", s.summary);
    }
    if let Some(w) = &s.warning {
        println!("! {w}");
    }
    let Some(release) = details.release else {
        println!("\n{}", details.unavailable_reason.unwrap_or_default());
        return Ok(());
    };
    if let Some(installed) = &s.installed_version {
        println!("Installed on this system: {installed}");
    }
    if release.published.is_empty() {
        println!("\nVersion {}", release.version);
    } else {
        println!("\nRelease {} ({})", release.version, release.published);
    }
    if let Some(reason) = &details.unavailable_reason {
        println!("{reason}");
    } else {
        println!("Works on {}:", catalog.platform.title());
    }
    for (n, o) in release.options.iter().enumerate() {
        let mark = if n == 0 { "*" } else { " " };
        println!("{mark} {}. {:<46} {:<30} {}", n + 1, o.asset.name, o.label(), human_size(o.asset.size));
        if let Some(note) = &o.verdict.note {
            println!("       note: {note}");
        }
        if let Some(cmd) = &o.plan.command {
            println!("       $ {cmd}");
        }
    }
    if !release.hidden.is_empty() {
        println!("Hidden ({}):", release.hidden.len());
        for h in &release.hidden {
            println!("    {:<46} {}", h.name, h.reason);
        }
    }
    Ok(())
}

fn install_cmd(
    catalog: &Catalog,
    dirs: &Dirs,
    state_path: &Path,
    id: &str,
    choice: Option<&String>,
) -> Result<(), String> {
    let details = catalog.details(&parse_id(id)?).map_err(|e| e.to_string())?;
    let release = details.release.clone().ok_or_else(|| details.unavailable_reason.clone().unwrap_or_default())?;
    let n: usize = match choice {
        Some(c) => c.parse().map_err(|_| format!("\"{c}\" is not an option number"))?,
        None => 1,
    };
    let option = release.options.get(n.wrapping_sub(1)).ok_or_else(|| {
        details
            .unavailable_reason
            .clone()
            .unwrap_or_else(|| format!("there is no option {n}; see `crumpet-fetch show {id}`"))
    })?;
    for step in &option.plan.steps {
        println!("- {step}");
    }
    let http = catalog.http();
    let mut last = 0;
    let outcome = install::execute(
        &option.plan,
        &option.asset,
        http.as_ref(),
        dirs,
        // Tests of this program must not open a file manager on whoever runs them.
        &|path: &std::path::Path| match std::env::var_os("BILBY_NO_OPEN") {
            Some(_) => Ok(()),
            None => install::open_with_system(path),
        },
        &mut |done, total| {
            if let Some(total) = total.filter(|t| *t > 0) {
                let pct = done * 100 / total;
                if pct >= last + 10 {
                    last = pct;
                    eprintln!("  {pct}%");
                }
            }
            true
        },
    )
    .map_err(|e| e.to_string())?;
    println!("{}", outcome.message);
    record(dirs, state_path, &details, &release.version, option, &outcome)
}

/// Keep an install that went through in the library, as the app does (see
/// `install::finish`): its entry, its menu entry, and the file of the version before
/// taken away.
fn record(
    dirs: &Dirs,
    state_path: &Path,
    details: &crumpet_fetch::model::AppDetails,
    version: &str,
    option: &crumpet_fetch::model::InstallOption,
    outcome: &install::Outcome,
) -> Result<(), String> {
    use install::finish::{self, Keeper, Step};
    if finish::keeper(&option.plan.action) != Keeper::Library {
        return Ok(());
    }
    let mut state = state_to_change(state_path).map_err(|e| format!("installed, but {e}"))?;
    let id = details.summary.id.to_string();
    let before = state.installed(&id).cloned();
    let mut finished = finish::finish(finish::Done {
        summary: &details.summary,
        name: &details.summary.name,
        version,
        label: &option.label(),
        file_name: &option.asset.name,
        outcome,
        before: before.as_ref(),
        is_bilby: false,
        kept_at: None,
        seen: None,
        offered: None,
        now: now_unix(),
    });
    for step in &finished.steps {
        match step {
            Step::MenuEntry { id, name, file } => {
                if install::add_menu_entry(dirs, id, name, file).is_ok() {
                    println!("Added to your app menu.");
                }
            }
            Step::RemoveOld(old) => {
                install::remove_placed(dirs, old);
            }
            Step::BecomeStore(_) => {}
        }
    }
    // Extra content for a GOG game went into that game: it leaves the library with it.
    finished.entry.inside = install::gog::put_into(&option.asset.url, outcome).unwrap_or_default();
    state.record_install(finished.entry);
    state.save(state_path).map_err(|e| format!("installed, but the library could not be saved: {e}"))
}

/// Install the updates the library's apps have: every one, or those named. As in the
/// app: the best file for this computer, and not an app held at its version or an
/// update the person chose to skip.
fn upgrade(catalog: &Catalog, dirs: &Dirs, state_path: &Path, named: &[String]) -> Result<(), String> {
    let state = State::load(state_path);
    let wanted: Vec<&InstalledApp> = state
        .library
        .iter()
        .filter(|app| named.is_empty() || named.iter().any(|id| id.eq_ignore_ascii_case(&app.id)))
        .collect();
    if let Some(unknown) = named.iter().find(|id| !wanted.iter().any(|app| app.id.eq_ignore_ascii_case(id))) {
        return Err(format!("{unknown} is not in the library; see `crumpet-fetch library`"));
    }
    // (Only what has an id that can be read: each answer below is matched to its app
    // by its place in the list.)
    let wanted: Vec<_> = wanted.into_iter().filter(|a| AppId::parse(&a.id).is_some()).collect();
    let apps: Vec<_> = wanted.iter().filter_map(|a| Some((AppId::parse(&a.id)?, a.version.clone()))).collect();
    let statuses = catalog.check_updates(&apps);
    let (mut done, mut failed) = (0, 0);
    for (app, status) in wanted.iter().zip(statuses) {
        let UpdateStatus::Available { version, .. } = status else { continue };
        if app.held || version == app.skipped_version {
            println!("{}: {version} is there, left as you asked", app.id);
            continue;
        }
        println!("{}: {} → {version}", app.id, app.version);
        let attempt = (|| -> Result<(), String> {
            let details = catalog.details(&parse_id(&app.id)?).map_err(|e| e.to_string())?;
            let release =
                details.release.clone().ok_or_else(|| details.unavailable_reason.clone().unwrap_or_default())?;
            let option = release.options.first().ok_or("nothing for this computer in the new version")?;
            let http = catalog.http();
            let outcome = install::execute(
                &option.plan,
                &option.asset,
                http.as_ref(),
                dirs,
                &|path: &std::path::Path| match std::env::var_os("BILBY_NO_OPEN") {
                    Some(_) => Ok(()),
                    None => install::open_with_system(path),
                },
                &mut |_, _| true,
            )
            .map_err(|e| e.to_string())?;
            record(dirs, state_path, &details, &release.version, option, &outcome)
        })();
        match attempt {
            Ok(()) => done += 1,
            Err(e) => {
                failed += 1;
                eprintln!("  could not be updated: {e}");
            }
        }
    }
    match (done, failed) {
        (0, 0) => println!("Everything is up to date."),
        _ => println!("{done} updated, {failed} not."),
    }
    if failed > 0 {
        return Err(format!("{failed} could not be updated"));
    }
    Ok(())
}

/// Take an app out of the library, and uninstall what the store put on this computer
/// for it: a file it placed (in its own Applications folder only), its menu entry, a
/// Flatpak. What the system's package manager installed is its to remove: that it is
/// still there is said.
fn remove(dirs: &Dirs, state_path: &Path, id: &str) -> Result<(), String> {
    let mut state = state_to_change(state_path)?;
    let entry = state.remove(id).ok_or_else(|| format!("{id} is not in the library; see `crumpet-fetch library`"))?;
    if let (true, Some(path)) = (entry.store_managed, entry.path.as_deref()) {
        if install::remove_placed(dirs, Path::new(path)) {
            println!("Removed {path}");
        }
    }
    install::remove_menu_entry(dirs, &entry.id);
    let bundled = Some(entry.flatpak.as_str()).filter(|f| install::flatpak_app_id_ok(f));
    if let Some(app_id) = entry.id.strip_prefix("flathub:").or(bundled) {
        let ran = std::process::Command::new(&dirs.flatpak)
            .args(["uninstall", "--noninteractive", "--assumeyes", app_id])
            .status();
        match ran {
            Ok(status) if status.success() => println!("Flatpak uninstalled {app_id}."),
            _ => eprintln!("Flatpak could not uninstall {app_id}: run `flatpak uninstall {app_id}`."),
        }
    }
    state.save(state_path).map_err(|e| format!("the library could not be saved: {e}"))?;
    println!("{} is no longer in the library.", entry.name);
    let systems = AppId::parse(&entry.id).is_some_and(|id| {
        use crumpet_fetch::model::SourceKind::*;
        matches!(id.source, Pacman | Apt | Dnf | Zypper | Aur | Snap | Winget | Homebrew)
    });
    if systems {
        println!("It is still installed: your system's own package manager put it there, and removes it.");
    }
    Ok(())
}

fn library(catalog: &Catalog, state_path: &Path, check: bool) {
    let state = State::load(state_path);
    if state.library.is_empty() {
        println!("Nothing here yet. Apps you install with `crumpet-fetch install` are listed here.");
        return;
    }
    let statuses = if check {
        let apps: Vec<_> =
            state.library.iter().filter_map(|a| Some((AppId::parse(&a.id)?, a.version.clone()))).collect();
        catalog.check_updates(&apps)
    } else {
        vec![]
    };
    for (i, app) in state.library.iter().enumerate() {
        let status = match statuses.get(i) {
            Some(UpdateStatus::Available { version, .. }) if *version == app.skipped_version => {
                format!("up to date (skipping {version})")
            }
            Some(UpdateStatus::Available { version, .. }) => format!("update available: {version}"),
            Some(UpdateStatus::UpToDate) => "up to date".to_string(),
            Some(UpdateStatus::Unknown(why)) => format!("could not check: {why}"),
            None => String::new(),
        };
        println!("{:<34} {:<14} {:<28} {}", app.id, app.version, app.label, status);
    }
}

/// Write the library and favourites to a file (or standard output) to move or share.
fn export(state_path: &Path, to: Option<&String>) -> Result<(), String> {
    let text = State::load(state_path).backup_json().map_err(|e| e.to_string())?;
    match to {
        Some(file) => {
            std::fs::write(file, text).map_err(|e| format!("couldn't write {file}: {e}"))?;
            println!("Saved to {file}");
        }
        None => println!("{text}"),
    }
    Ok(())
}

/// The state, to be changed and saved again: not where the file is there and could
/// not be read, since saving would replace the library and settings in it.
fn state_to_change(state_path: &Path) -> Result<State, String> {
    match State::open(state_path) {
        (_, crumpet_fetch::state::Opened::Unreadable(why)) => {
            Err(format!("the library could not be saved: {} could not be read ({why})", state_path.display()))
        }
        (state, _) => Ok(state),
    }
}

/// Merge an exported file into this device's library and favourites.
fn import(state_path: &Path, file: &str) -> Result<(), String> {
    let mut state = state_to_change(state_path)?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("couldn't read {file}: {e}"))?;
    let (apps, favourites) = state.restore(&text).map_err(|e| e.to_string())?;
    state.save(state_path).map_err(|e| e.to_string())?;
    println!(
        "Added {apps} to the library and {favourites} to favourites. Run `crumpet-fetch updates` to see what is newer."
    );
    Ok(())
}

/// What waits for the system itself, and installing it: the same code the app's
/// device page runs.
fn system(catalog: &Catalog, what: Option<&str>) -> Result<(), String> {
    use crumpet_fetch::os;
    let host = os::RealHost;
    let report = os::describe(&host, &catalog.platform);
    if report.managers.is_empty() {
        return Err(match report.note.is_empty() {
            true => "there is nothing here that Crumpet Store can update".to_string(),
            false => report.note.clone(),
        });
    }
    let check = os::check(&host, &report);
    for problem in &check.problems {
        eprintln!("{problem}");
    }
    match what {
        None => {
            println!("{}: {} waiting", report.name, check.pending.len());
            for pending in &check.pending {
                println!("  {:<40} {} → {}  ({})", pending.name, pending.from, pending.to, pending.manager.label());
            }
            if check.restart_needed {
                println!("A restart is needed to finish an earlier update.");
            }
            if let Some(newer) = &check.newer_release {
                println!("A newer release of this system is out: {newer}. Its own upgrader moves to it.");
            }
            Ok(())
        }
        // The system's packages and Flatpaks. The tools are run whatever the lists on
        // disk say is waiting: each fetches fresh lists itself, which a check without
        // a password cannot (a server just set up knows of nothing waiting). Firmware
        // is left out: it is asked for by name, never brought along.
        Some("update") => {
            let mut packages = report.clone();
            packages.managers.retain(|manager| *manager != os::Manager::Firmware);
            if packages.managers.is_empty() {
                return Err("there is nothing here but firmware; see `crumpet-fetch system firmware`".to_string());
            }
            os::update(&host, &packages, &mut |line| println!("{line}")).map_err(|e| e.to_string())?;
            said_after(&host, &report);
            Ok(())
        }
        // The firmware of this device and what is plugged into it, through fwupd.
        Some("firmware") => {
            let waiting: Vec<os::Pending> =
                check.pending.iter().filter(|p| p.manager == os::Manager::Firmware).cloned().collect();
            if waiting.is_empty() {
                println!("No firmware is waiting.");
                return Ok(());
            }
            os::update_waiting(&host, &report, &waiting, &mut |line| println!("{line}")).map_err(|e| e.to_string())?;
            said_after(&host, &report);
            Ok(())
        }
        Some(other) => Err(format!("`system {other}` is not something crumpet-fetch does; see `crumpet-fetch help`")),
    }
}

/// How things stand once the tools have run.
fn said_after(host: &dyn crumpet_fetch::os::Host, report: &crumpet_fetch::os::Report) {
    let after = crumpet_fetch::os::check(host, report);
    println!("Done. {} still waiting.", after.pending.len());
    if after.restart_needed {
        println!("Restart this device to finish.");
    }
}

/// A self-check against whatever the catalog talks to. Each line is one thing a person
/// would otherwise discover by something not working.
fn doctor(catalog: &Catalog, demo: bool) -> Result<(), String> {
    // Probe with an app the featured list says exists for this machine.
    let first = catalog.featured().into_iter().flat_map(|s| s.apps).find(|a| a.id.source == SourceKind::GitHub);
    let (query, probe) = match &first {
        Some(app) => (app.name.clone(), app.id.clone()),
        None => ("ripgrep".to_string(), AppId::new(SourceKind::GitHub, "BurntSushi/ripgrep")),
    };
    let query = query.as_str();
    let mut problems = 0;
    let mut report = |ok: bool, line: String| {
        println!("{} {line}", if ok { "ok  " } else { "FAIL" });
        if !ok {
            problems += 1;
        }
    };

    println!("Checking as {}{}", catalog.platform.title(), if demo { " (demo catalog)" } else { "" });
    let sources: Vec<_> = catalog.active_sources().iter().map(|s| s.label()).collect();
    report(!sources.is_empty(), format!("sources for this machine: {}", sources.join(", ")));

    let outcome = catalog.search(query);
    for error in &outcome.errors {
        report(false, error.clone());
    }
    report(
        outcome.errors.is_empty(),
        format!(
            "search \"{query}\": {} installable, {} without a file for this machine",
            outcome.apps.len(),
            outcome.hidden
        ),
    );

    match catalog.details(&probe) {
        Ok(details) => match details.release.as_ref().and_then(|r| r.options.first().map(|o| (r, o))) {
            Some((release, option)) => report(
                true,
                format!("{probe} {}: would install {} ({})", release.version, option.asset.name, option.label()),
            ),
            None => report(false, format!("{probe}: {}", details.unavailable_reason.unwrap_or_default())),
        },
        Err(e) => report(false, format!("{probe}: {e}")),
    }

    // The featured list ships inside the app and promises each entry works here.
    // Hold it to that: one request per entry.
    let featured: Vec<_> = catalog.featured().into_iter().flat_map(|s| s.apps).collect();
    let mut seen = std::collections::HashSet::new();
    let mut checked = 0;
    for app in featured.iter().filter(|a| seen.insert(a.id.clone())) {
        checked += 1;
        match catalog.details(&app.id) {
            Ok(details) if details.unavailable_reason.is_none() => {}
            Ok(details) => {
                report(false, format!("featured {}: {}", app.id, details.unavailable_reason.unwrap_or_default()))
            }
            Err(e) => report(false, format!("featured {}: {e}", app.id)),
        }
    }
    report(true, format!("checked {checked} featured apps"));

    if let Some(quota) = catalog.quota() {
        report(quota.remaining > 0, quota.describe(crumpet_fetch::state::now_unix()));
    }
    if problems == 0 {
        println!("\nAll checks passed.");
        Ok(())
    } else {
        Err(format!("{problems} check{} failed", if problems == 1 { "" } else { "s" }))
    }
}

fn classify(catalog: &Catalog, name: &str) {
    match crumpet_fetch::asset::classify(name) {
        None => println!("{name}: not an installable file (checksum, signature, source, ...)"),
        Some(info) => {
            let v = crumpet_fetch::compat::evaluate(&info, &catalog.platform);
            println!("{name}");
            println!("  format   {}", info.format.label());
            println!("  system   {:?}", info.os);
            println!("  cpu      {:?}", info.arch);
            println!(
                "  on {}: {:?}{}",
                catalog.platform.title(),
                v.level,
                v.note.map(|n| format!(" ({n})")).unwrap_or_default()
            );
        }
    }
}

/// Follow each recipe against the real website, and say what it found, asking for
/// each file to see that it is there. Nothing is downloaded or installed. Fails when any recipe, or any file of one, is not found.
fn recipe_check(catalog: &Catalog, files: &[String]) -> Result<(), String> {
    // Asked afresh every time: an answer remembered from before a recipe was mended
    // would say it still fails.
    let http = crumpet_fetch::http::NetHttp::new(None);
    let mut failed = 0;
    for file in files {
        let recipe = match crumpet_fetch::recipe::read_file(Path::new(file)) {
            Ok(recipe) => recipe,
            Err(why) => {
                println!("✗ {file}: {why}");
                failed += 1;
                continue;
            }
        };
        match recipe.run(&http) {
            Err(e) => {
                println!("✗ {} ({file}): {e}", recipe.name);
                failed += 1;
            }
            Ok(found) => {
                // Said after everything was looked at, under one mark for the recipe.
                let mut said = Vec::new();
                let mut wrong = found.missing.len();
                for one in &found.files {
                    let what = match crumpet_fetch::asset::classify(&one.name) {
                        Some(info) => format!("{}, {:?}, {:?}", info.format.label(), info.os, info.arch),
                        None => "not a file Crumpet Store installs".to_string(),
                    };
                    let here = crumpet_fetch::asset::classify(&one.name)
                        .map(|info| format!("{:?}", crumpet_fetch::compat::evaluate(&info, &catalog.platform).level))
                        .unwrap_or_else(|| "-".to_string());
                    said.push(format!("    {}  ({what}; on this device: {here})", one.name));
                    said.push(format!("      {}", one.url));
                    if let Some(sum) = &one.sha256 {
                        said.push(format!("      sha256 {sum}"));
                    }
                    wrong += usize::from(crumpet_fetch::asset::classify(&one.name).is_none());
                    // Is the file really there? The address is asked for and the
                    // answer dropped unread, so nothing is downloaded.
                    if let Err(e) = crumpet_fetch::http::Http::lands_at(&http, &one.url) {
                        said.push(format!("      ✗ the file does not answer: {e}"));
                        wrong += 1;
                    }
                }
                for missing in &found.missing {
                    said.push(format!("    not found: {missing}"));
                }
                println!("{} {} {}", if wrong == 0 { "✓" } else { "✗" }, recipe.name, found.version);
                println!("{}", said.join("\n"));
                failed += usize::from(wrong > 0);
            }
        }
    }
    match failed {
        0 => Ok(()),
        n => Err(format!("{n} of the recipes need mending")),
    }
}

/// Write every recipe in a folder as the one list that is published. A folder with a
/// broken recipe in it makes no list, so that a mistake is noticed where it was made.
fn recipe_index(folder: &str, to: Option<&String>) -> Result<(), String> {
    let (recipes, bad) = crumpet_fetch::recipe::read_folder(Path::new(folder));
    if let Some((path, why)) = bad.first() {
        return Err(format!("{}: {why}", path.display()));
    }
    if recipes.is_empty() {
        return Err(format!("there are no recipes in {folder}"));
    }
    let text = crumpet_fetch::recipe::as_shelf(&recipes);
    match to {
        Some(file) => {
            std::fs::write(file, text).map_err(|e| format!("cannot write {file}: {e}"))?;
            println!("Wrote {} recipes to {file}", recipes.len());
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// Check run recipes for form, and say of each what an install would do with it.
fn run_recipe_check(files: &[String]) -> Result<(), String> {
    let mut wrong = 0;
    for file in files {
        let path = Path::new(file);
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| crumpet_fetch::runrecipe::read(&text, &name));
        match read {
            Ok(recipe) => {
                println!("✓ {}", recipe.name);
                for (name, value) in crumpet_fetch::winrun::told_by(&recipe) {
                    println!("    sets {name}={value}");
                }
                if !recipe.winetricks.is_empty() {
                    println!("    puts in first: {}", recipe.winetricks.join(", "));
                }
                for written in &recipe.files {
                    println!("    writes {}", written.path);
                }
                if let Some(program) = &recipe.program {
                    println!("    starts {program}");
                }
                match &recipe.tried {
                    Some(tried) => println!("    run for real on {} with {}", tried.date, tried.proton),
                    None => println!("    not yet run for real by anyone"),
                }
            }
            Err(why) => {
                wrong += 1;
                println!("✗ {file}\n    {why}");
            }
        }
    }
    match wrong {
        0 => Ok(()),
        n => Err(format!("{n} of the run recipes need mending")),
    }
}

/// Put a folder of run recipes together as the one list that is published.
fn run_recipe_index(folder: &str, to: Option<&String>) -> Result<(), String> {
    let (recipes, bad) = crumpet_fetch::runrecipe::read_folder(Path::new(folder));
    if let Some((path, why)) = bad.first() {
        return Err(format!("{}: {why}", path.display()));
    }
    let text = crumpet_fetch::runrecipe::as_shelf(&recipes);
    match to {
        Some(file) => {
            std::fs::write(file, text).map_err(|e| format!("cannot write {file}: {e}"))?;
            println!("Wrote {} run recipes to {file}", recipes.len());
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// Draft a run recipe from one of Lutris's install scripts: what a run recipe can
/// say is taken over and printed, and what it cannot is listed after it, for whoever
/// writes the recipe to weigh. Nothing is run and nothing is installed.
fn run_recipe_from_lutris(catalog: &Catalog, name: &str, which: Option<&String>) -> Result<(), String> {
    let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !plain {
        return Err("give Lutris's own name for it, in small letters and hyphens: ubisoft-connect".into());
    }
    let which = which.and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).max(1) - 1;
    let answer = catalog.http().get(&format!("https://lutris.net/api/installers/{name}")).map_err(|e| e.to_string())?;
    let (recipe, left_out) = crumpet_fetch::runrecipe::from_lutris(&answer, which)?;
    print!("{}", crumpet_fetch::runrecipe::as_text(&recipe));
    if let Some(problem) = recipe.problem() {
        eprintln!("\nAs drafted it is not yet in good form: {problem}");
    }
    if !left_out.is_empty() {
        eprintln!("\nLeft out, for you to weigh ({}):", left_out.len());
        for line in &left_out {
            eprintln!("  - {line}");
        }
    }
    eprintln!("\nThis is a draft. Run it for real before proposing it, and say so under \"tried\".");
    Ok(())
}

/// Check a recipe, then print the address of the page on GitHub that proposes it for
/// the shared list, with the file already filled in. Nothing is sent from here: the
/// person opens the address and sends it under their own GitHub account.
fn recipe_share(catalog: &Catalog, file: &str) -> Result<(), String> {
    recipe_check(catalog, std::slice::from_ref(&file.to_string()))?;
    let recipe = crumpet_fetch::recipe::read_file(Path::new(file))?;
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    println!();
    println!("It works. To share it, open this address and press \"Propose new file\":");
    println!(
        "https://github.com/OnCrumpet/fetch-recipes/new/main/recipes?filename={}.json&value={}",
        recipe.id,
        crumpet_fetch::http::url_encode(&text)
    );
    Ok(())
}

/// AppImages already on the computer, and where each says its updates come from.
fn scan(folders: &[String]) {
    let folders: Vec<std::path::PathBuf> = if folders.is_empty() {
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
        ["Applications", "Downloads", "Desktop", ".local/bin", "bin", "AppImages"]
            .iter()
            .map(|f| home.join(f))
            .collect()
    } else {
        folders.iter().map(std::path::PathBuf::from).collect()
    };
    let found = crumpet_fetch::found::appimages(&folders);
    if found.is_empty() {
        println!("No AppImages found.");
    }
    for app in found {
        let from = app.id.map(|id| id.to_string()).unwrap_or_else(|| "does not say where its updates are".to_string());
        println!("{}  {}  {}\n    {}", app.name, app.version, from, app.path.display());
    }
}

/// Speak to the person's qBittorrent from a terminal: to see that the address, name
/// and password are right, and to try what the app does with it.
///
/// ```text
///   crumpet-fetch qbittorrent <address> <name> <password> version
///   crumpet-fetch qbittorrent <address> <name> <password> add <magnet link>
///   crumpet-fetch qbittorrent <address> <name> <password> progress <hash>
///   crumpet-fetch qbittorrent <address> <name> <password> search <words>...
/// ```
fn qbittorrent(catalog: &Catalog, args: &[String]) -> Result<(), String> {
    use crumpet_fetch::qbittorrent::{sign_in, Connection};
    let connection = Connection { address: args[0].clone(), name: args[1].clone(), password: args[2].clone() };
    let http = catalog.http();
    let session = sign_in(http.as_ref(), &connection).map_err(|e| e.to_string())?;
    match (args[3].as_str(), &args[4..]) {
        ("version", _) => println!("{}", session.version().map_err(|e| e.to_string())?),
        ("add", [link]) => {
            session.add(link).map_err(|e| e.to_string())?;
            println!("Handed to qBittorrent.");
        }
        ("progress", [hash]) => match session.progress(hash).map_err(|e| e.to_string())? {
            Some(p) => println!(
                "{}: {:.1}%{} in {}",
                p.name,
                p.done * 100.0,
                if p.finished { ", finished" } else { "" },
                p.path
            ),
            None => println!("qBittorrent does not have that torrent."),
        },
        ("search", words) if !words.is_empty() => {
            let found =
                session.search(&words.join(" "), std::time::Duration::from_secs(20)).map_err(|e| e.to_string())?;
            for (_, one) in &found {
                println!("{:>6} seeds  {:>10}  {}", one.seeds.unwrap_or(0), one.size.unwrap_or(0), one.name);
            }
            println!("{} found", found.len());
        }
        _ => {
            return Err(
                "use: qbittorrent <address> <name> <password> version | add <link> | progress <hash> | search <words>"
                    .to_string(),
            )
        }
    }
    Ok(())
}

/// Fetch a torrent with Crumpet Store's own client into a folder, saying how far it is
/// until all of it is here: to try the client without the app.
///
/// ```text
///   crumpet-fetch torrent <magnet link, address or .torrent file> <folder>
/// ```
fn fetch_torrent(link: &str, folder: &str) -> Result<(), String> {
    use crumpet_fetch::torrent::Client;
    let folder = std::path::Path::new(folder);
    let hash = match crumpet_fetch::torrent::from_magnet(link) {
        Some(torrent) => torrent.hash,
        None => return Err("give a magnet link: the hash in it is what progress is asked by".to_string()),
    };
    let client = crumpet_fetch::torrent_client::Own::new(folder, &folder.join(".bilby-torrent-notes"));
    client.add(&hash, link).map_err(|e| e.to_string())?;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        match client.progress(&hash) {
            Some(p) if p.finished => {
                println!("All here: {}", p.path);
                return Ok(());
            }
            Some(p) if p.trouble => return Err("the client reports a problem".to_string()),
            Some(p) if p.waiting => println!("looking for others who have it…"),
            Some(p) => println!("{:5.1}%  {}", p.done * 100.0, p.name),
            None => return Err("the client does not have it".to_string()),
        }
    }
}

/// Ask the person's Prowlarr or Jackett from a terminal: which it is, and, given
/// words, what it finds for them.
///
/// ```text
///   crumpet-fetch indexers <address> <API key> [words...]
/// ```
fn indexers(catalog: &Catalog, args: &[String]) -> Result<(), String> {
    use crumpet_fetch::indexers::{check, search, Connection};
    let connection = Connection { address: args[0].clone(), key: args[1].clone() };
    let http = catalog.http();
    let (kind, what) = check(http.as_ref(), &connection).map_err(|e| e.to_string())?;
    println!("{what}");
    if args.len() > 2 {
        let found = search(http.as_ref(), &connection, kind, &args[2..].join(" ")).map_err(|e| e.to_string())?;
        for (site, one) in found.iter().take(12) {
            let (seeds, leech) = (one.seeds.unwrap_or(0), one.leech.unwrap_or(0));
            let day = one.published.map(crumpet_fetch::model::date_from_unix).unwrap_or_default();
            println!(
                "{seeds:>5} seeds {leech:>4} leech  {:>12}  {day:10}  {site}: {}",
                one.size.unwrap_or(0),
                one.name
            );
            println!("      {}  |  {}", one.link.chars().take(70).collect::<String>(), one.page);
        }
        println!("{} found", found.len());
    }
    Ok(())
}
