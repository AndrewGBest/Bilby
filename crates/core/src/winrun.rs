//! Windows programs on Linux, set up by the store so that they just run.
//!
//! A program made for Windows runs on Linux through Proton, Valve's build of Wine.
//! The store does not carry Proton itself. It fetches `umu-run`, the small launcher
//! Lutris and Heroic use (Open Wine Components, GPL-3.0, run as a program of its own),
//! and `umu-run` fetches Proton and the runtime it needs the first time it is used:
//! about 700 MB, once, shared by every Windows program.
//!
//! Each program gets a folder of its own under the store's Applications folder:
//!
//! ```text
//! Applications/Windows/.runner/umu-run      the launcher, checked against a pinned SHA-256
//! Applications/Windows/<app>/prefix/        its own Windows: nothing is shared between apps
//! Applications/Windows/<app>/run            what starts it; the app menu's entry runs this
//! Applications/Windows/.settings            how Windows programs are run, in general
//! Applications/Windows/<app>/settings       and what this one program does differently
//! Applications/Windows/<app>/recipe         what its run recipe sets, where it has one
//! ```
//!
//! so removing the program is removing its folder. A program that needs more than
//! Proton as it comes (a library put in first, one of its own switched off, a
//! setting written before it starts) gets that from a run recipe (see `runrecipe`),
//! found by its installer's name or address. Installing is: fetch the launcher
//! if it is not there, run the program's installer in its folder (without questions,
//! where the kind of installer is one that can be told to ask none), find what it
//! installed, and write `run`.
//!
//! [Run for real on Arch Linux on 2026-11-23 with umu-launcher 1.4.4 and
//! UMU-Proton 11.0: Notepad++'s installer was fetched, installed without a question,
//! and the program started from its launcher. That first time took about 670 MB of
//! downloads and 2.1 GB of disk. One program on one machine with no graphics card:
//! games, and installers that ask questions, have not been tried.]

use crate::error::{Error, Result};
use crate::http::Http;
use crate::install::Dirs;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const UMU_VERSION: &str = "1.4.4";
pub const UMU_URL: &str =
    "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4/umu-launcher-1.4.4-zipapp.tar";
/// The SHA-256 GitHub publishes for that file.
pub const UMU_SHA256: &str = "eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851";

/// The name of what starts an installed program, inside its folder.
const RUN: &str = "run";

/// Which Proton runs a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Proton {
    /// Not said: whatever the general choice is (and in general, the standard one).
    #[default]
    Unset,
    /// UMU-Proton, built from Valve's own: the steady choice.
    Standard,
    /// GE-Proton, a community build with newer fixes: some games need it.
    Ge,
}

/// How Windows programs are run: in general, or what one program does differently.
/// What a program does not say, it takes from the general choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Choices {
    pub proton: Proton,
    /// Show MangoHud's figures (frames a second, temperatures) over the program.
    pub overlay: Option<bool>,
    /// Start it through GameMode, which asks the system for its full speed.
    pub gamemode: Option<bool>,
}

/// Where the general choices are kept.
pub fn general_choices(dirs: &Dirs) -> PathBuf {
    root(dirs).join(".settings")
}

/// Where one program's own choices are kept.
pub fn app_choices(folder: &Path) -> PathBuf {
    folder.join("settings")
}

impl Choices {
    /// The choices as lines the launcher reads: a few fixed lines, each of which the
    /// store wrote whole, so nothing a person types ever lands in them.
    fn lines(&self) -> String {
        let mut text = String::from("# Written by Crumpet Store. Change these in Crumpet Store's Settings.\n");
        match self.proton {
            Proton::Unset => {}
            Proton::Standard => text.push_str("unset PROTONPATH\n"), // (not shown)
            Proton::Ge => text.push_str("export PROTONPATH=GE-Proton\n"),
        }
        match self.overlay {
            None => {}
            Some(true) => text.push_str("export MANGOHUD=1\n"),
            Some(false) => text.push_str("unset MANGOHUD\n"), // (not shown)
        }
        match self.gamemode {
            None => {}
            Some(true) => text.push_str("BILBY_GAMEMODE=1\n"),
            Some(false) => text.push_str("BILBY_GAMEMODE=\n"),
        }
        text
    }

    /// Read them back from such a file. Lines that are not the store's are ignored.
    pub fn read(file: &Path) -> Choices {
        let mut choices = Choices::default();
        for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
            match line.trim() {
                "unset PROTONPATH" => choices.proton = Proton::Standard, // (not shown)
                "export PROTONPATH=GE-Proton" => choices.proton = Proton::Ge,
                "export MANGOHUD=1" => choices.overlay = Some(true),
                "unset MANGOHUD" => choices.overlay = Some(false), // (not shown)
                "BILBY_GAMEMODE=1" => choices.gamemode = Some(true),
                "BILBY_GAMEMODE=" => choices.gamemode = Some(false),
                _ => {}
            }
        }
        choices
    }

    /// Keep them. Choices that say nothing leave no file.
    pub fn write(&self, file: &Path) -> Result<()> {
        if *self == Choices::default() {
            let _ = std::fs::remove_file(file);
            return Ok(());
        }
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, self.lines())?;
        Ok(())
    }

    /// These, with whatever they leave unsaid taken from `general`.
    pub fn over(self, general: Choices) -> Choices {
        Choices {
            proton: if self.proton == Proton::Unset { general.proton } else { self.proton },
            overlay: self.overlay.or(general.overlay),
            gamemode: self.gamemode.or(general.gamemode),
        }
    }
}

/// Where Windows programs and what runs them are kept.
pub fn root(dirs: &Dirs) -> PathBuf {
    dirs.applications.join("Windows")
}

/// The folder of one program, named after where it comes from so that a newer
/// version of the same program lands in the same place.
pub fn folder_for(dirs: &Dirs, url: &str) -> PathBuf {
    let rest = url.split("://").nth(1).unwrap_or(url);
    // A release file on a code host is owner/repo; anything else, its site and file.
    let parts: Vec<&str> = rest.split(['/', '?', '#']).filter(|part| !part.is_empty()).collect();
    let named = match parts.as_slice() {
        [host, owner, repo, "releases", ..] | [host, owner, repo, "-", "releases", ..] => {
            format!("{host}-{owner}-{repo}")
        }
        [host, .., file] => format!("{host}-{}", file.rsplit_once('.').map_or(*file, |(stem, _)| stem)),
        _ => "app".to_string(),
    };
    let safe: String = named
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c.to_ascii_lowercase() } else { '-' })
        .take(80)
        .collect();
    root(dirs).join(safe.trim_matches(|c| c == '-' || c == '.'))
}

/// Is this file what starts a Windows program the store set up? Then its folder.
pub fn folder_of(dirs: &Dirs, program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let ours = folder.parent()? == root(dirs)
        && program.file_name().is_some_and(|name| name == RUN)
        && !folder.file_name()?.to_string_lossy().starts_with('.');
    ours.then(|| folder.to_path_buf())
}

/// The launcher, if it is here already: the store's own copy, else one the system has.
pub fn find_runner(dirs: &Dirs) -> Option<PathBuf> {
    let own = root(dirs).join(".runner").join("umu-run");
    if own.is_file() {
        return Some(own);
    }
    dirs.programs.iter().map(|dir| dir.join("umu-run")).find(|path| path.is_file())
}

/// Can Windows programs be set up here at all? The launcher is a Python program.
pub fn python(dirs: &Dirs) -> Option<PathBuf> {
    dirs.programs.iter().map(|dir| dir.join("python3")).find(|path| path.is_file())
}

/// Fetch the launcher, check it is the file that was pinned, and put it in place.
pub fn fetch_runner(
    http: &dyn Http,
    dirs: &Dirs,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    fetch_runner_from(http, dirs, UMU_URL, UMU_SHA256, progress)
}

pub fn fetch_runner_from(
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    sha256: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let home = root(dirs).join(".runner");
    std::fs::create_dir_all(&home)?;
    let parcel = home.join("umu.tar");
    let actual = http.download(url, &parcel, progress)?;
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(&parcel);
        return Err(Error::DigestMismatch { expected: sha256.to_string(), actual });
    }
    // One file is wanted out of it, by its exact name; nothing else is written.
    let mut found = None;
    let mut archive = tar::Archive::new(std::fs::File::open(&parcel)?);
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() == Path::new("umu/umu-run") && entry.header().entry_type().is_file() {
            let target = home.join("umu-run");
            let mut out = std::fs::File::create(&target)?;
            std::io::copy(&mut entry, &mut out)?;
            found = Some(target);
            break;
        }
    }
    let _ = std::fs::remove_file(&parcel);
    let runner = found.ok_or_else(|| Error::Parse("The launcher was not in the file that was fetched.".to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&runner, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(runner)
}

/// The kinds of installer that can be told to ask no questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installer {
    /// Nullsoft's (NSIS): `/S`.
    Nullsoft,
    /// Inno Setup: `/VERYSILENT` and friends.
    Inno,
    /// Something else: it is run as it is, and may show its own windows.
    Unknown,
}

impl Installer {
    /// What tells it to install without asking.
    pub fn quiet(self) -> &'static [&'static str] {
        match self {
            Installer::Nullsoft => &["/S"],
            Installer::Inno => &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"],
            Installer::Unknown => &[],
        }
    }
}

const INNO_MARK: &[u8] = b"Inno Setup Setup Data"; // (not shown)

/// Which kind of installer a file is, from the marks each kind leaves in it. Only
/// the first part of the file is read: the marks are in the program, not its cargo.
pub fn installer_kind(file: &Path) -> Installer {
    use std::io::Read;
    let mut head = Vec::new();
    let Ok(opened) = std::fs::File::open(file) else { return Installer::Unknown };
    if opened.take(8 * 1024 * 1024).read_to_end(&mut head).is_err() {
        return Installer::Unknown;
    }
    let has = |mark: &[u8]| head.windows(mark.len()).any(|window| window == mark);
    if has(b"Nullsoft.NSIS") || has(b"NullsoftInst") {
        Installer::Nullsoft
    } else if has(INNO_MARK) || has(b"JR.Inno.Setup") {
        Installer::Inno
    } else {
        Installer::Unknown
    }
}

/// Every program in the places an installer puts one, inside a program's own Windows.
pub fn programs_in(prefix: &Path) -> HashSet<PathBuf> {
    fn walk(folder: &Path, depth: usize, found: &mut HashSet<PathBuf>) {
        // What every Windows has from the start is nobody's app.
        // Folder names (not shown).
        const NOT_APPS: &[&str] = &[
            "Internet Explorer",    // (not shown)
            "Windows Media Player", // (not shown)
            "Windows NT",           // (not shown)
            "Common Files",         // (not shown)
        ];
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if depth > 0 && !NOT_APPS.contains(&name.as_str()) {
                    walk(&path, depth - 1, found);
                }
            } else if name.to_ascii_lowercase().ends_with(".exe") {
                found.insert(path);
            }
        }
    }
    let drive = prefix.join("drive_c");
    let mut found = HashSet::new();
    // (The third is where every installer from GOG puts its game.)
    const PLACES: [&str; 3] = [
        "Program Files",       // (not shown)
        "Program Files (x86)", // (not shown)
        "GOG Games",           // (not shown)
    ];
    for place in PLACES {
        walk(&drive.join(place), 3, &mut found);
    }
    // Programs that install for one person only.
    if let Ok(people) = std::fs::read_dir(drive.join("users")) {
        for person in people.flatten() {
            walk(&person.path().join("AppData").join("Local").join("Programs"), 3, &mut found);
        }
    }
    found
}

/// The program an installer installed: of what is there now and was not before, the
/// one that is the app and not its helpers. Nearest the top of its folder first, then
/// the one whose name is most like the installer's, then the largest.
pub fn installed_program(before: &HashSet<PathBuf>, now: &HashSet<PathBuf>, installer: &str) -> Option<PathBuf> {
    const HELPERS: &[&str] = &["unins", "setup", "update", "crash", "helper", "redist", "install", "elevat", "report"];
    let squash =
        |text: &str| -> String { text.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase() };
    // "7z2409-x64" is "7z": the letters and digits before the version begins.
    let wanted: String = {
        let stem = installer.rsplit_once('.').map_or(installer, |(stem, _)| stem).to_lowercase();
        let lead: String = stem.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        if lead.len() >= 2 {
            lead
        } else {
            squash(&stem).chars().take(2).collect()
        }
    };
    let mut fresh: Vec<&PathBuf> = now
        .iter()
        .filter(|path| !before.contains(*path))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            !HELPERS.iter().any(|helper| name.contains(helper))
        })
        .collect();
    fresh.sort_by_key(|path| {
        let name = squash(&path.file_stem().unwrap_or_default().to_string_lossy());
        let alike = !wanted.is_empty() && (name.starts_with(&wanted) || wanted.starts_with(&name));
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        (path.components().count(), !alike, std::cmp::Reverse(size), path.to_path_buf())
    });
    fresh.first().map(|path| path.to_path_buf())
}

/// What a run of the launcher is told: whose Windows this is, and to apply no
/// game-specific fixes (this is a program, not a game the fixes know).
fn told(prefix: &Path) -> [(&'static str, String); 2] {
    [("WINEPREFIX", prefix.display().to_string()), ("GAMEID", "umu-default".to_string())]
}

/// What a run recipe adds to that, each as a name and a value: which game this is
/// to the fixes Proton shares with Lutris and Heroic, the libraries it overrides,
/// its settings, and the Proton it asks for.
pub fn told_by(recipe: &crate::runrecipe::RunRecipe) -> Vec<(String, String)> {
    let mut said: Vec<(String, String)> = Vec::new();
    if let Some(umu) = &recipe.umu {
        said.push(("GAMEID".to_string(), umu.id.clone()));
        if !umu.store.is_empty() {
            said.push(("STORE".to_string(), umu.store.clone()));
        }
    }
    if !recipe.overrides.is_empty() {
        said.push(("WINEDLLOVERRIDES".to_string(), recipe.overrides_setting()));
    }
    said.extend(recipe.environment.iter().map(|(name, value)| (name.clone(), value.clone())));
    if recipe.proton.as_deref() == Some("ge") {
        said.push(("PROTONPATH".to_string(), "GE-Proton".to_string()));
    }
    said
}

/// The name a program's folder goes by, which is what its choice of recipe is kept under.
pub fn key_of(folder: &Path) -> String {
    folder.file_name().unwrap_or_default().to_string_lossy().to_string()
}

/// The id of the run recipe a program was last set up with, if it was with one.
pub fn recipe_of(folder: &Path) -> Option<String> {
    let text = std::fs::read_to_string(recipe_file(folder)).ok()?;
    let id = text.lines().next()?.split('"').nth(1)?;
    (!id.is_empty()).then(|| id.to_string())
}

/// The person chose another recipe, or none, for a program that is installed: what
/// the recipe sets changes from its next start. What a recipe puts into its Windows
/// (pieces, files) is put there when it is installed, so for those it is installed
/// again.
pub fn set_recipe(folder: &Path, recipe: Option<&crate::runrecipe::RunRecipe>) -> Result<()> {
    match recipe {
        Some(recipe) => write_recipe(folder, recipe),
        None => match std::fs::remove_file(recipe_file(folder)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
    }
}

/// Where it is kept which game a program is, to the fixes Proton shares with Lutris
/// and Heroic (see `umu`), for its launcher to read. Read before its run recipe, so
/// that a recipe which names the game has the last word.
pub fn game_file(folder: &Path) -> PathBuf {
    folder.join("game") // (not shown)
}

/// Say which game a program is (its number in the umu database, and the store it
/// came from as the database names it), or with `None` that it is none known. Both
/// are checked before they are written where a shell reads them.
pub fn set_game(folder: &Path, game: Option<(&str, &str)>) -> Result<()> {
    match game {
        Some((id, store)) if crate::umu::id_ok(id) && crate::umu::store_ok(store) => {
            let text = format!(
                "# Written by Crumpet Store: which game this is in the umu database.\nexport GAMEID='{id}'\nexport STORE='{store}'\n"
            );
            std::fs::write(game_file(folder), text)?;
            Ok(())
        }
        Some(_) => Err(Error::Unsupported("That is not a game's number in the umu database.".to_string())),
        None => match std::fs::remove_file(game_file(folder)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
    }
}

/// Where what a program's run recipe sets is kept, for its launcher to read.
pub fn recipe_file(folder: &Path) -> PathBuf {
    folder.join("recipe")
}

/// Write what a run recipe sets beside the program, as lines its launcher reads
/// each time it starts. Written by the store from values it has checked, each in
/// single quotes, inside which nothing has a meaning.
pub fn write_recipe(folder: &Path, recipe: &crate::runrecipe::RunRecipe) -> Result<()> {
    let mut text =
        format!("# Written by Crumpet Store from the run recipe \"{}\". Rewritten on every install.\n", recipe.id);
    // A recipe that names the game and no store means no store: one written down
    // for the game before (see `set_game`) is not to go with another game's number.
    if recipe.umu.as_ref().is_some_and(|umu| umu.store.is_empty()) {
        text.push_str("unset STORE\n");
    }
    for (name, value) in told_by(recipe) {
        text.push_str(&format!("export {name}='{}'\n", value.replace('\'', "'\\''")));
    }
    std::fs::write(recipe_file(folder), text)?;
    Ok(())
}

/// The Proton a folder's programs run on, as the launcher is told it: nothing for
/// the standard one. Read from the general choices and the program's own.
/// The Proton a program is run on where it is not the standard one.
pub fn proton_for(folder: &Path) -> Option<&'static str> {
    let general = folder.parent().map(|root| Choices::read(&root.join(".settings"))).unwrap_or_default();
    match Choices::read(&app_choices(folder)).over(general).proton {
        Proton::Ge => Some("GE-Proton"),
        _ => None,
    }
}

/// Open one of Windows' own tools in a program's Windows, without waiting for it:
/// `winecfg`, its settings. Only tools the store names.
pub fn open_tool(dirs: &Dirs, folder: &Path, tool: &str) -> Result<()> {
    if tool != "winecfg" {
        return Err(Error::Unsupported(format!("\"{tool}\" is not a tool this opens")));
    }
    let runner = find_runner(dirs)
        .ok_or_else(|| Error::Unsupported("What runs Windows programs is not on this device.".to_string()))?;
    let prefix = folder.join("prefix");
    let mut command = std::process::Command::new(runner);
    command.arg(tool).envs(told(&prefix)).stdin(std::process::Stdio::null());
    command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Some(proton) = proton_for(folder) {
        command.env("PROTONPATH", proton);
    }
    command.spawn().map(|_| ()).map_err(|e| Error::Unsupported(format!("It could not be opened: {e}")))
}

/// Run a Windows program and wait for it, giving up (and stopping it) when
/// `keep_going` says so. What it printed last is kept for the reason it failed.
pub fn run(
    runner: &Path,
    prefix: &Path,
    program: &Path,
    args: &[&str],
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    run_until(runner, prefix, program, args, keep_going, &mut || false)
}

/// Ask what is running Windows programs to stop, and make it if it will not: asked,
/// it takes everything it started with it.
fn stop(child: &mut std::process::Child) {
    let asked = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(if asked { 10 } else { 0 });
    while std::time::Instant::now() < until {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The same, and also done when `finished` says the program's work is over although
/// something it started is still running (an installer that leaves a window of
/// Windows' own open behind it would otherwise be waited for forever).
pub fn run_until(
    runner: &Path,
    prefix: &Path,
    program: &Path,
    args: &[&str],
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
    finished: &mut dyn FnMut() -> bool,
) -> Result<()> {
    run_with(runner, prefix, program, args, &[], keep_going, finished)
}

/// The same, told also what the program's run recipe sets (see [`told_by`]).
pub fn run_with(
    runner: &Path,
    prefix: &Path,
    program: &Path,
    args: &[&str],
    recipe_says: &[(String, String)],
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
    finished: &mut dyn FnMut() -> bool,
) -> Result<()> {
    std::fs::create_dir_all(prefix)?;
    let log = prefix.with_extension("log");
    let said = std::fs::File::create(&log)?;
    let mut child = std::process::Command::new(runner)
        .arg(program)
        .args(args)
        .envs(told(prefix))
        // What its run recipe sets, over that; and then the Proton the person
        // chose, over the recipe's: the same it will run on afterwards.
        .envs(recipe_says.iter().map(|(name, value)| (name.as_str(), value.as_str())))
        .envs(prefix.parent().and_then(proton_for).map(|proton| ("PROTONPATH", proton)))
        .stdin(std::process::Stdio::null())
        .stdout(said.try_clone()?)
        .stderr(said)
        .spawn()
        .map_err(|e| Error::Unsupported(format!("What runs Windows programs could not be started: {e}")))?;
    loop {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => {
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                let last = text.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("it said nothing");
                let last: String = last.chars().take(200).collect();
                return Err(Error::Unsupported(format!("The Windows program did not finish: {last}")));
            }
            None if !keep_going(0, None) => {
                stop(&mut child);
                return Err(Error::Cancelled);
            }
            None if finished() => {
                stop(&mut child);
                return Ok(());
            }
            None => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    }
}

/// Write what starts an installed program: a small script, so that the app menu, the
/// store's Open button and a terminal all start it the same way.
pub fn write_launcher(folder: &Path, runner: &Path, program: &Path) -> Result<PathBuf> {
    write_launcher_with(folder, runner, program, &[])
}

/// The same, for a program that is told something each time it starts (by its run
/// recipe): those words come before whatever the person passes.
pub fn write_launcher_with(folder: &Path, runner: &Path, program: &Path, arguments: &[String]) -> Result<PathBuf> {
    write_launcher_from(folder, runner, program, arguments, None)
}

/// The same, for a program that must be started from a folder of its own (`from`): it
/// reads files beside itself by names that only mean something there.
pub fn write_launcher_from(
    folder: &Path,
    runner: &Path,
    program: &Path,
    arguments: &[String],
    from: Option<&Path>,
) -> Result<PathBuf> {
    // Inside single quotes nothing has a meaning but the quote itself.
    let quoted = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', "'\\''"));
    let prefix = folder.join("prefix");
    let mut script = String::from("#!/bin/sh\n# Written by Crumpet Store: starts a Windows program through Proton.\n");
    script.push_str("BILBY_GAMEMODE=\n");
    // Whose Windows this is, first; then which game it is, where that is known;
    // then what its run recipe sets, where it has one; then how it is run: the general choices, and this program's own over
    // them. So the person's choice of Proton stands over a recipe's. Read each time
    // it starts, so that a change in Settings needs nothing rewritten.
    for (name, value) in told(&prefix) {
        script.push_str(&format!("export {name}={}\n", quoted(Path::new(&value))));
    }
    let general = folder.parent().map(|root| root.join(".settings")).unwrap_or_default();
    for choices in [game_file(folder), recipe_file(folder), general, app_choices(folder)] {
        script.push_str(&format!("[ -r {0} ] && . {0}\n", quoted(&choices)));
    }
    if let Some(from) = from {
        script.push_str(&format!("cd {} || exit 1\n", quoted(from)));
    }
    let told_each_time: String = arguments.iter().map(|word| format!(" {}", quoted(Path::new(word)))).collect();
    let start = format!("{} {}{told_each_time} \"$@\"", quoted(runner), quoted(program));
    script.push_str("if [ \"$BILBY_GAMEMODE\" = 1 ] && command -v gamemoderun >/dev/null 2>&1; then\n");
    script.push_str(&format!("    exec gamemoderun {start}\nfi\n"));
    script.push_str(&format!("exec {start}\n"));
    let path = folder.join(RUN);
    std::fs::write(&path, script)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(path)
}

/// How often an installer's folder is looked at, and how long nothing may change in
/// it before the installing is taken to be over.
const SETTLE_LOOK: std::time::Duration = std::time::Duration::from_secs(5);
const SETTLED_AFTER: std::time::Duration = std::time::Duration::from_secs(45);

/// How much is in a folder: the sizes of its files and how many there are, as one
/// number that changes when anything is written. Links are not followed.
fn written(folder: &Path, depth: usize) -> u64 {
    if depth > 24 {
        return 0;
    }
    let mut total = 0u64;
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            total = total.wrapping_add(written(&entry.path(), depth + 1));
        } else if kind.is_file() {
            total = total.wrapping_add(entry.metadata().map(|meta| meta.len()).unwrap_or(0)).wrapping_add(1);
        }
    }
    total
}

/// Set a downloaded Windows installer up as an app: the whole of it, start to finish.
/// Returns what starts the app.
pub fn install(
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    installer: &Path,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    if python(dirs).is_none() && find_runner(dirs).is_none() {
        return Err(Error::Unsupported(
            "Windows programs need Python 3 to be set up here, and it is not on this device.".to_string(),
        ));
    }
    let runner = match find_runner(dirs) {
        Some(runner) => runner,
        None => fetch_runner(http, dirs, progress)?,
    };
    let folder = folder_for(dirs, url);
    let prefix = folder.join("prefix");
    std::fs::create_dir_all(&prefix)?;
    let before = programs_in(&prefix);
    let kind = installer_kind(installer);
    let name = installer.file_name().unwrap_or_default().to_string_lossy().to_string();
    // What is known about getting this program to work, if anything is: its run
    // recipe, the person's own first. Its settings are kept beside the program, its
    // files written, and the pieces it names put in, all before the installer runs.
    // Which one, where several fit: what the person chose for this program on its
    // page; else their own; else one that enough people on this kind of system say
    // works. One without that weight waits to be chosen.
    let offered = crate::runrecipe::offers(http, &dirs.config.join("run-recipes"), &name, url);
    let chosen = crate::runrecipe::chosen(&dirs.config, &key_of(&folder));
    let system = crate::runrecipe::system_here();
    let recipe = crate::runrecipe::pick(&offered, chosen.as_deref(), &system).map(|offer| offer.recipe.clone());
    let recipe_says = recipe.as_ref().map(told_by).unwrap_or_default();
    // Its pieces are put in without their licences being shown (winetricks is told
    // to be quiet): only those the person accepted, on the app's page, where each is
    // named with where to read it. None is ever accepted for them unseen.
    if let Some(recipe) = &recipe {
        let owed: Vec<String> = recipe
            .winetricks
            .iter()
            .map(|piece| crate::agreements::of_winetricks(piece))
            .filter(|agreement| !accepted.contains(&agreement.key))
            .map(|agreement| agreement.name)
            .collect();
        if !owed.is_empty() {
            return Err(Error::Unsupported(format!(
                "What this program needs comes with licences you have not accepted yet: {}. Install it from its page, where they are shown to read first.",
                owed.join("; ")
            )));
        }
    }
    match &recipe {
        Some(recipe) => {
            crate::install::journal::note(format!("Following the run recipe for {}.", recipe.name));
            write_recipe(&folder, recipe)?;
            crate::runrecipe::write_files(recipe, &prefix)?;
            if !recipe.winetricks.is_empty() {
                crate::install::journal::note(format!(
                    "Putting in what it needs first: {}.",
                    recipe.winetricks.join(", ")
                ));
                let pieces: Vec<&str> = recipe.winetricks.iter().map(String::as_str).collect();
                run_with(&runner, &prefix, Path::new("winetricks"), &pieces, &recipe_says, progress, &mut || false)?;
            }
        }
        // None any more (it had one at an earlier install): nothing of it is left to be read.
        None => {
            let _ = std::fs::remove_file(recipe_file(&folder));
        }
    }
    // Some installers finish their work and leave something of Windows' own running,
    // which would be waited for forever. Once a program has appeared and nothing has
    // been written for a while, the installing is over.
    let mut last_look = std::time::Instant::now();
    let mut still: Option<(u64, std::time::Instant)> = None;
    let mut finished = || {
        if last_look.elapsed() < SETTLE_LOOK {
            return false;
        }
        last_look = std::time::Instant::now();
        if installed_program(&before, &programs_in(&prefix), &name).is_none() {
            still = None;
            return false;
        }
        let size = written(&prefix.join("drive_c"), 0);
        match still {
            Some((same, since)) if same == size => since.elapsed() >= SETTLED_AFTER,
            _ => {
                still = Some((size, std::time::Instant::now()));
                false
            }
        }
    };
    // What the installer is told: what its recipe says, else what its kind takes.
    let asked: Vec<&str> = match recipe.as_ref().and_then(|recipe| recipe.installer_arguments.as_ref()) {
        Some(words) => words.iter().map(String::as_str).collect(),
        None => kind.quiet().to_vec(),
    };
    run_with(&runner, &prefix, installer, &asked, &recipe_says, progress, &mut finished)?;
    // Where its recipe says the program is, when it is there; else what appeared.
    let named = recipe.as_ref().and_then(|recipe| recipe.program.as_ref()).map(|path| prefix.join(path));
    let arguments = recipe.as_ref().map(|recipe| recipe.arguments.clone()).unwrap_or_default();
    let program = match named
        .filter(|path| path.is_file())
        .or_else(|| installed_program(&before, &programs_in(&prefix), &name))
    {
        Some(program) => program,
        // Nothing was installed: the file is the program itself. It is kept in its
        // folder, since the downloads folder is the person's to tidy.
        None => {
            let kept = folder.join(&name);
            std::fs::copy(installer, &kept)?;
            kept
        }
    };
    write_launcher_with(&folder, &runner, &program, &arguments)
}

/// What is written beside a program for its launcher to read at each start (see
/// [`set_game`] and [`write_recipe`]), read back as names and values: the game's
/// number first, its recipe after, so that the recipe has the last word there too.
pub(crate) fn kept_beside(folder: &Path) -> Vec<(String, String)> {
    [game_file(folder), recipe_file(folder)]
        .iter()
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .flat_map(|text| {
            text.lines()
                .filter_map(|line| {
                    // "unset STORE": what was said of it before no longer holds.
                    if let Some(name) = line.strip_prefix("unset ") {
                        return Some((name.trim().to_string(), None));
                    }
                    let (name, value) = line.strip_prefix("export ")?.split_once("='")?;
                    Some((name.to_string(), Some(value.strip_suffix('\'')?.replace("'\\''", "'"))))
                })
                .collect::<Vec<_>>()
        })
        .fold(Vec::new(), |mut said: Vec<(String, String)>, (name, value)| {
            said.retain(|(earlier, _)| *earlier != name);
            said.extend(value.map(|value| (name, value)));
            said
        })
}

/// Has a Windows program been set up in this folder: its own Windows, and what starts it?
pub fn is_set_up(folder: &Path) -> bool {
    folder.join("prefix").is_dir() && folder.join(RUN).is_file()
}

/// Run one more installer in the Windows of a program that is already set up: extra
/// content for a game, which its installer puts beside the game it finds there. The
/// game's launcher and choices are left as they are, and nothing new is started by it.
///
/// It is over when the installer ends. One that leaves a window of Windows' own
/// behind it would be waited for forever: it is also over once `seen` says its work
/// is there to be seen and nothing more has been written for a while. (Not sooner:
/// an installer writes into Windows' own folders long before it gets to the game.)
///
/// \[Run for real on Arch on 2026-12-05 with a real GOG account: a 6 MB add-on for a
/// game set up through Proton. Its installer found the game by itself and wrote
/// its files into the game's folder (three `goggame-<number>` files and an
/// uninstaller of its own); it ended by itself, with nothing left running. One
/// that asks a question, or does not find its game, has not been met.\]
pub fn add_to(
    dirs: &Dirs,
    folder: &Path,
    installer: &Path,
    seen: &dyn Fn(&Path) -> bool,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<()> {
    let not_here = || {
        Error::Unsupported(
            "This is extra content for a game that is not installed here. Install the game first.".to_string(),
        )
    };
    if !is_set_up(folder) {
        return Err(not_here());
    }
    let runner = find_runner(dirs).ok_or_else(not_here)?;
    let prefix = folder.join("prefix");
    let mut last_look = std::time::Instant::now();
    let mut still: Option<(u64, std::time::Instant)> = None;
    let mut finished = || {
        if last_look.elapsed() < SETTLE_LOOK {
            return false;
        }
        last_look = std::time::Instant::now();
        if !seen(&prefix) {
            still = None;
            return false;
        }
        let size = written(&prefix.join("drive_c"), 0);
        match still {
            Some((same, since)) if same == size => since.elapsed() >= SETTLED_AFTER,
            _ => {
                still = Some((size, std::time::Instant::now()));
                false
            }
        }
    };
    // Told what the game itself is told each time it starts: which game it is, and
    // what its run recipe sets.
    let recipe_says = kept_beside(folder);
    run_with(&runner, &prefix, installer, installer_kind(installer).quiet(), &recipe_says, progress, &mut finished)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The licences of every piece a test's recipe names, as the person would have
    /// accepted them on the app's page.
    fn every_piece_accepted() -> Vec<String> {
        ["d3dcompiler_43", "corefonts", "vcrun2022", "webview2", "riched20", "msls31", "arial"]
            .iter()
            .map(|piece| crate::agreements::of_winetricks(piece).key)
            .collect()
    }

    fn dirs(tag: &str) -> Dirs {
        let root = std::env::temp_dir().join(format!("bilby-winrun-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Dirs {
            downloads: root.join("dl"),
            applications: root.join("apps"),
            menu: root.join("menu"),
            flatpak: root.join("flatpak-program"),
            elevate: root.join("elevate-program"),
            terminal: None,
            flatpak_roots: vec![],
            programs: Vec::new(),
            cache: root.join("cache"),
            config: root.join("config"),
            desktop: None,
        }
    }

    #[test]
    fn what_is_kept_beside_a_program_is_read_back_as_its_launcher_reads_it() {
        let dirs = dirs("kept");
        let folder = root(&dirs).join("a-game");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(kept_beside(&folder).is_empty());
        set_game(&folder, Some(("umu-123", "gog"))).unwrap();
        let said = |name: &str, value: &str| (name.to_string(), value.to_string());
        assert_eq!(kept_beside(&folder), [said("GAMEID", "umu-123"), said("STORE", "gog")]);
        // Its recipe has the last word, and one that names a game and no store takes
        // the store away: another game's number must not go with this one's store.
        std::fs::write(
            recipe_file(&folder),
            "# a note\nunset STORE\nexport GAMEID='umu-9'\nexport SAID='it'\\''s here'\nnot a line of ours\n",
        )
        .unwrap();
        assert_eq!(kept_beside(&folder), [said("GAMEID", "umu-9"), said("SAID", "it's here")]);
        // With no game set up there, nothing is run and nothing is fetched.
        assert!(!is_set_up(&folder));
        let refused = add_to(&dirs, &folder, Path::new("setup.exe"), &|_| true, &mut |_, _| true).unwrap_err();
        assert!(refused.to_string().contains("Install the game first"), "{refused}");
    }

    #[test]
    fn a_program_has_one_folder_whatever_its_version() {
        let dirs = dirs("folders");
        let one = folder_for(
            &dirs,
            "https://github.com/notepad-plus-plus/notepad-plus-plus/releases/download/v8.9/npp.8.9.Installer.x64.exe",
        );
        let next = folder_for(
            &dirs,
            "https://github.com/notepad-plus-plus/notepad-plus-plus/releases/download/v9.0/npp.9.0.Installer.x64.exe",
        );
        assert_eq!(one, next);
        assert_eq!(one, root(&dirs).join("github.com-notepad-plus-plus-notepad-plus-plus"));
        // Nothing in an address can lead out of the folder.
        let odd = folder_for(&dirs, "https://example.org/../../etc/Some App (1).exe?x=../y");
        assert_eq!(odd.parent().unwrap(), root(&dirs));
        assert!(!odd.file_name().unwrap().to_string_lossy().contains(".."), "{odd:?}");
        assert_eq!(folder_of(&dirs, &one.join("run")), Some(one.clone()));
        assert_eq!(folder_of(&dirs, &one.join("prefix").join("run")), None);
        assert_eq!(folder_of(&dirs, &root(&dirs).join(".runner").join("run")), None);
        assert_eq!(folder_of(&dirs, &dirs.applications.join("run")), None);
    }

    #[test]
    #[cfg(unix)]
    fn a_program_runs_as_the_general_choices_say_unless_it_says_otherwise() {
        use std::os::unix::fs::PermissionsExt;
        let dirs = dirs("choices");
        let folder = root(&dirs).join("thing");
        std::fs::create_dir_all(&folder).unwrap();
        // A stand-in for the launcher that writes down how it was run.
        let fake = root(&dirs).join("umu-run");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho \"proton=${PROTONPATH:-standard} hud=${MANGOHUD:-0} $@\" > \"$WINEPREFIX/../ran\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(folder.join("prefix")).unwrap();
        let launcher = write_launcher(&folder, &fake, &folder.join("prefix").join("thing.exe")).unwrap();
        let ran = || {
            // Whatever the person's own shell has set is not what decides.
            let status = std::process::Command::new(&launcher).env("PROTONPATH", "something-else").status().unwrap();
            assert!(status.success());
            std::fs::read_to_string(folder.join("ran")).unwrap()
        };
        let (general, own) = (general_choices(&dirs), app_choices(&folder));

        // Nothing chosen: no file is left, and it runs as it always did.
        Choices::default().write(&general).unwrap();
        assert!(!general.exists());
        assert!(ran().starts_with("proton=something-else hud=0"), "nothing said, nothing changed");
        // In general: GE-Proton, with the figures shown.
        let wanted = Choices { proton: Proton::Ge, overlay: Some(true), gamemode: None };
        wanted.write(&general).unwrap();
        assert_eq!(Choices::read(&general), wanted);
        assert!(ran().starts_with("proton=GE-Proton hud=1"));
        // This program alone: the standard Proton and no figures.
        let mine = Choices { proton: Proton::Standard, overlay: Some(false), gamemode: Some(true) };
        mine.write(&own).unwrap();
        assert_eq!(Choices::read(&own), mine);
        assert!(ran().starts_with("proton=standard hud=0"));
        assert_eq!(Choices::default().over(wanted), wanted);
        assert_eq!(mine.over(wanted), mine);
        assert_eq!(proton_for(&folder), None);
        std::fs::remove_file(&own).unwrap();
        assert_eq!(proton_for(&folder), Some("GE-Proton"));
        // A line that is not the store's changes nothing when read back.
        std::fs::write(&own, "rm -rf /\nexport PROTONPATH=/somewhere\nexport MANGOHUD=1\n").unwrap();
        assert_eq!(Choices::read(&own), Choices { overlay: Some(true), ..Choices::default() });
        assert!(open_tool(&dirs, &folder, "regedit; rm -rf /").is_err());
    }

    #[test]
    fn installers_that_can_be_quiet_are_known_by_their_marks() {
        let dirs = dirs("kinds");
        std::fs::create_dir_all(&dirs.cache).unwrap();
        let file = |name: &str, body: &[u8]| {
            let path = dirs.cache.join(name);
            std::fs::write(&path, body).unwrap();
            path
        };
        assert_eq!(installer_kind(&file("a.exe", b"MZ....Nullsoft.NSIS.exehead....")), Installer::Nullsoft);
        assert_eq!(installer_kind(&file("b.exe", b"MZ....Inno Setup Setup Data (6.2.0)....")), Installer::Inno);
        assert_eq!(installer_kind(&file("c.exe", b"MZ....just a program....")), Installer::Unknown);
        assert_eq!(installer_kind(&dirs.cache.join("missing.exe")), Installer::Unknown);
        assert_eq!(Installer::Nullsoft.quiet(), ["/S"]);
        assert!(Installer::Inno.quiet().contains(&"/VERYSILENT") && Installer::Unknown.quiet().is_empty());
    }

    #[test]
    fn the_app_is_told_from_its_helpers() {
        let dirs = dirs("programs");
        let prefix = dirs.cache.join("prefix");
        let put = |path: &str, size: usize| {
            let full = prefix.join("drive_c").join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(&full, vec![0u8; size]).unwrap();
            full
        };
        put("Program Files/Internet Explorer/iexplore.exe", 10);
        put("windows/notepad.exe", 10);
        let before = programs_in(&prefix);
        assert!(before.is_empty(), "what Windows starts with is nobody's app: {before:?}");
        let app = put("Program Files/7-Zip/7zFM.exe", 900);
        put("Program Files/7-Zip/7z.exe", 500);
        put("Program Files/7-Zip/7zG.exe", 600);
        put("Program Files/7-Zip/Uninstall.exe", 5000);
        put("Program Files/7-Zip/Lang/extra/deep/tool.exe", 9000);
        let now = programs_in(&prefix);
        assert_eq!(installed_program(&before, &now, "7z2409-x64.exe"), Some(app));
        // One that installs for one person, under a name unlike its installer's: the largest.
        let own = put("users/steamuser/AppData/Local/Programs/Thing/Thing.exe", 700);
        put("users/steamuser/AppData/Local/Programs/Thing/crashpad_handler.exe", 9000);
        let later = programs_in(&prefix);
        assert_eq!(installed_program(&now, &later, "setup-v2.exe"), Some(own));
        assert_eq!(installed_program(&later, &later, "setup.exe"), None);
    }

    #[test]
    #[cfg(unix)]
    fn an_installer_is_run_in_its_own_folder_and_given_a_launcher() {
        use std::os::unix::fs::PermissionsExt;
        let mut dirs = dirs("install");
        // A stand-in for the launcher, on the PATH: it "installs" by making the app,
        // and writes down what it was told.
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("umu-run");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho \"$GAMEID $@\" >> \"$WINEPREFIX/../told\"\nmkdir -p \"$WINEPREFIX/drive_c/Program Files/7-Zip\"\nprintf app > \"$WINEPREFIX/drive_c/Program Files/7-Zip/7zFM.exe\"\nprintf u > \"$WINEPREFIX/drive_c/Program Files/7-Zip/Uninstall.exe\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        dirs.programs = vec![bin];
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        let installer = dirs.downloads.join("7z2409-x64.exe");
        std::fs::write(&installer, b"MZ..Nullsoft.NSIS.exehead..").unwrap();

        struct NoNet;
        impl Http for NoNet {
            // Only the list of run recipes is asked for, and there is none to be had.
            fn get(&self, url: &str) -> Result<String> {
                // (At its new home first, then where it was: see `moved`.)
                assert!(
                    url == crate::runrecipe::SHARED
                        || crate::moved::new_home(crate::runrecipe::SHARED).as_deref() == Some(url),
                    "{url}"
                );
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                unreachable!("the launcher is here already: nothing is fetched")
            }
        }
        let url = "https://www.7-zip.org/a/7z2409-x64.exe";
        let launcher = install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        let folder = folder_for(&dirs, url);
        assert_eq!(launcher, folder.join("run"));
        assert_eq!(folder_of(&dirs, &launcher), Some(folder.clone()));
        // The installer was told to ask nothing, in the app's own Windows.
        let told = std::fs::read_to_string(folder.join("told")).unwrap();
        assert_eq!(told.trim(), format!("umu-default {} /S", installer.display()));
        // What starts it runs the app, not its uninstaller, in the same Windows.
        let script = std::fs::read_to_string(&launcher).unwrap();
        assert!(script.contains(&format!("export WINEPREFIX='{}'", folder.join("prefix").display())), "{script}");
        assert!(script.contains("7-Zip/7zFM.exe' \"$@\"") && !script.contains("Uninstall"), "{script}");
        assert!(std::fs::metadata(&launcher).unwrap().permissions().mode() & 0o111 != 0);
        // Started, it runs the launcher on the app.
        assert!(std::process::Command::new(&launcher).arg("--flag").status().unwrap().success());
        let told = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(told.lines().last().unwrap().ends_with("7-Zip/7zFM.exe --flag"), "{told}");

        // Without the launcher and without Python, it says so before fetching anything.
        dirs.programs = Vec::new();
        let none = install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap_err();
        assert!(none.to_string().contains("Python 3"), "{none}");
    }

    #[test]
    fn the_launcher_is_only_taken_if_it_is_the_file_that_was_pinned() {
        use sha2::{Digest, Sha256};
        // A parcel like the real one: the launcher, and something that is not wanted.
        let mut parcel = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut parcel);
            for (name, body) in [("umu/umu-run", &b"#!/usr/bin/env python3\n"[..]), ("umu/../../evil", &b"x"[..])] {
                let mut header = tar::Header::new_gnu();
                header.set_size(body.len() as u64);
                header.set_mode(0o755);
                header.set_entry_type(tar::EntryType::Regular);
                // Set the name as bytes: a parcel may name anything.
                header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
                header.set_cksum();
                builder.append(&header, body).unwrap();
            }
            builder.finish().unwrap();
        }
        struct Serves(Vec<u8>);
        impl Http for Serves {
            fn get(&self, _: &str) -> Result<String> {
                unreachable!()
            }
            fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                std::fs::write(dest, &self.0)?;
                Ok(crate::http::hex(&Sha256::digest(&self.0)))
            }
        }
        let sum = crate::http::hex(&Sha256::digest(&parcel));
        let dirs = dirs("fetch");
        let http = Serves(parcel);
        let wrong =
            fetch_runner_from(&http, &dirs, "https://example.invalid/umu.tar", &"0".repeat(64), &mut |_, _| true);
        assert!(matches!(wrong, Err(Error::DigestMismatch { .. })));
        assert!(find_runner(&dirs).is_none(), "a file that is not the pinned one is not kept");
        let runner =
            fetch_runner_from(&http, &dirs, "https://example.invalid/umu.tar", &sum, &mut |_, _| true).unwrap();
        assert_eq!(find_runner(&dirs), Some(runner.clone()));
        assert_eq!(std::fs::read(&runner).unwrap(), b"#!/usr/bin/env python3\n");
        // Only the launcher was written: nothing else from the parcel, nowhere else.
        let written: Vec<_> =
            std::fs::read_dir(runner.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(written, ["umu-run"]);
        assert!(!dirs.applications.join("evil").exists() && !root(&dirs).join("evil").exists());
    }

    /// A game the umu database knows is started as that game; a run recipe that
    /// names the game has the last word; and only a number that is one is written.
    #[test]
    #[cfg(unix)]
    fn a_known_game_is_started_as_that_game() {
        use std::os::unix::fs::PermissionsExt;
        let dirs = dirs("known-game");
        let folder = root(&dirs).join("a-game");
        std::fs::create_dir_all(folder.join("prefix")).unwrap();
        let fake = folder.join("fake-umu-run");
        std::fs::write(&fake, "#!/bin/sh\necho \"id=$GAMEID store=$STORE\" > \"$WINEPREFIX/../told\"\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let run = write_launcher(&folder, &fake, &folder.join("game.exe")).unwrap();
        let told = || {
            assert!(std::process::Command::new(&run).status().unwrap().success());
            std::fs::read_to_string(folder.join("told")).unwrap().trim().to_string()
        };
        assert_eq!(told(), "id=umu-default store=");
        set_game(&folder, Some(("umu-61500", "gog"))).unwrap();
        assert_eq!(told(), "id=umu-61500 store=gog");
        // What its run recipe says of which game it is comes after, and stands.
        std::fs::write(recipe_file(&folder), "export GAMEID='umu-other'\nexport STORE='none'\n").unwrap();
        assert_eq!(told(), "id=umu-other store=none");
        // A recipe that names the game and no store: no store, not the one before.
        let recipe: crate::runrecipe::RunRecipe =
            serde_json::from_str(r#"{"id":"a-game","name":"A Game","umu":{"id":"umu-another"}}"#).unwrap();
        write_recipe(&folder, &recipe).unwrap();
        assert_eq!(told(), "id=umu-another store=");
        std::fs::remove_file(recipe_file(&folder)).unwrap();
        // Not a number of the database's: refused, and what was there stays.
        for (id, store) in [("61500", "gog"), ("umu-x'; touch /tmp/x; '", "gog"), ("umu-61500", "GOG; x")] {
            assert!(set_game(&folder, Some((id, store))).is_err(), "{id} {store}");
        }
        assert_eq!(told(), "id=umu-61500 store=gog");
        // No longer known: as any program.
        set_game(&folder, None).unwrap();
        set_game(&folder, None).unwrap();
        assert_eq!(told(), "id=umu-default store=");
    }

    #[test]
    #[cfg(unix)]
    fn a_program_with_a_run_recipe_is_set_up_as_its_recipe_says() {
        use std::os::unix::fs::PermissionsExt;
        let mut dirs = dirs("run-recipe");
        // A stand-in for the launcher: it writes down each thing it is asked and what
        // it was told with it, and "installs" where the real installer would.
        let bin = dirs.cache.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("umu-run");
        std::fs::write(
            &fake,
            "#!/bin/sh\necho \"id=$GAMEID store=$STORE proton=${PROTONPATH:-standard} dlls=$WINEDLLOVERRIDES nvapi=$PROTON_ENABLE_NVAPI :: $@\" >> \"$WINEPREFIX/../told\"\ncase \"$1\" in winetricks) exit 0;; esac\nmkdir -p \"$WINEPREFIX/drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher\"\nprintf app > \"$WINEPREFIX/drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe\"\nprintf big-helper-program > \"$WINEPREFIX/drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/upc.exe\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        dirs.programs = vec![bin];
        std::fs::create_dir_all(&dirs.downloads).unwrap();
        let installer = dirs.downloads.join("UbisoftConnectInstaller.exe");
        std::fs::write(&installer, b"MZ..some installer of no known kind..").unwrap();
        // The person's own recipe for it, with everything a recipe can say.
        let own = dirs.config.join("run-recipes");
        std::fs::create_dir_all(&own).unwrap();
        let recipe = r#"{
          "format": 1, "id": "ubisoft-connect", "name": "Ubisoft Connect",
          "installers": ["UbisoftConnectInstaller.exe"],
          "proton": "ge",
          "umu": { "id": "umu-ubisoftconnect", "store": "ubisoft" },
          "winetricks": ["d3dcompiler_43", "corefonts"],
          "overrides": { "nvapi,nvapi64": "disabled" },
          "environment": { "PROTON_ENABLE_NVAPI": "0" },
          "installer_arguments": ["/S"],
          "program": "drive_c/Program Files (x86)/Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe",
          "arguments": ["-quiet's"],
          "files": [ { "path": "drive_c/users/{user}/AppData/Local/Ubisoft Game Launcher/settings.yaml", "content": "overlay:\n  enabled: false\n" } ]
        }"#;
        std::fs::write(own.join("ubisoft-connect.json"), recipe).unwrap();

        struct NoNet;
        impl Http for NoNet {
            // The shared list is asked for (others may fit too) and is not to be had.
            fn get(&self, url: &str) -> Result<String> {
                // (At its new home first, then where it was: see `moved`.)
                assert!(
                    url == crate::runrecipe::SHARED
                        || crate::moved::new_home(crate::runrecipe::SHARED).as_deref() == Some(url),
                    "{url}"
                );
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                unreachable!("the launcher is here already: nothing is fetched")
            }
        }
        let url = "https://ubistatic3-a.akamaihd.net/orbit/launcher_installer/UbisoftConnectInstaller.exe";
        // Their licences not accepted: nothing is put in, and it says which.
        let owed = install(&NoNet, &dirs, url, &installer, &[], &mut |_, _| true).unwrap_err().to_string();
        assert!(owed.contains("DirectX") && owed.contains("core fonts"), "{owed}");
        assert!(!folder_for(&dirs, url).join("told").exists(), "nothing was run");
        let launcher = install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        let folder = folder_for(&dirs, url);
        let prefix = folder.join("prefix");
        // Its settings file was there before anything ran.
        let settings = prefix.join("drive_c/users/steamuser/AppData/Local/Ubisoft Game Launcher/settings.yaml");
        assert_eq!(std::fs::read_to_string(settings).unwrap(), "overlay:\n  enabled: false\n");
        // First the pieces it needs, then its installer, each told what the recipe sets.
        let told = std::fs::read_to_string(folder.join("told")).unwrap();
        let lines: Vec<&str> = told.lines().collect();
        let says = "id=umu-ubisoftconnect store=ubisoft proton=GE-Proton dlls=nvapi,nvapi64=d nvapi=0 ::";
        assert_eq!(lines[0], format!("{says} winetricks d3dcompiler_43 corefonts"));
        assert_eq!(lines[1], format!("{says} {} /S", installer.display()));
        // What starts it is the program the recipe names (not the larger file beside
        // it), reads what the recipe sets before the person's own choices, and
        // passes on what the recipe says to tell it, safely quoted.
        let script = std::fs::read_to_string(&launcher).unwrap();
        assert!(script.contains("Ubisoft Game Launcher/UbisoftConnect.exe' '-quiet'\\''s' \"$@\""), "{script}");
        let at = |what: &str| script.find(what).unwrap_or_else(|| panic!("{what} in {script}"));
        assert!(at("/recipe' ] && .") < at("/.settings' ] && ."), "the person's choices are read after the recipe's");
        assert_eq!(recipe_of(&folder).as_deref(), Some("ubisoft-connect"));
        let kept = std::fs::read_to_string(recipe_file(&folder)).unwrap();
        assert!(kept.contains("export GAMEID='umu-ubisoftconnect'") && kept.contains("export PROTONPATH='GE-Proton'"));
        assert!(kept.contains("export WINEDLLOVERRIDES='nvapi,nvapi64=d'") && kept.contains("export STORE='ubisoft'"));
        // Started, it is run as that game, and the person's own choice of Proton wins.
        std::fs::remove_file(folder.join("told")).unwrap();
        assert!(std::process::Command::new(&launcher).status().unwrap().success());
        let ran = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(ran.starts_with("id=umu-ubisoftconnect store=ubisoft proton=GE-Proton"), "{ran}");
        Choices { proton: Proton::Standard, ..Choices::default() }.write(&app_choices(&folder)).unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        assert!(std::process::Command::new(&launcher).status().unwrap().success());
        assert!(std::fs::read_to_string(folder.join("told")).unwrap().contains("proton=standard"));
        // Choosing no recipe on its page: installed again, nothing of the recipe is
        // followed, and it runs as any program does.
        crate::runrecipe::choose(&dirs.config, &key_of(&folder), Some("")).unwrap();
        std::fs::remove_file(folder.join("told")).unwrap();
        std::fs::write(&installer, b"MZ..some installer of no known kind..").unwrap();
        install(&NoNet, &dirs, url, &installer, &every_piece_accepted(), &mut |_, _| true).unwrap();
        assert_eq!(recipe_of(&folder), None);
        let plain = std::fs::read_to_string(folder.join("told")).unwrap();
        assert!(plain.starts_with("id=umu-default") && !plain.contains("winetricks"), "{plain}");
    }
}
