//! What "install" means for a given file on a given machine.
//!
//! [`plan`] is pure: it describes the steps, so the UI can show them before anything is
//! downloaded. [`execute`] carries the plan out.
//!
//! The store deliberately does not run anything as root itself. Native packages are
//! handed to the system's own installer (which asks for the password); AUR builds are
//! shown as a command for the person to run after reading the PKGBUILD.
//!
//! The rest of the module is what an install is made of: the folders it uses
//! ([`Dirs`]), menu entries, starting programs, Flatpak, AppImages without FUSE, and
//! removing what was installed.

use crate::asset::{AssetInfo, Format};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::Asset;
use crate::platform::{LinuxFamily, Platform};
use std::path::{Path, PathBuf};

mod appimage;
pub mod aur;
mod browser;
mod dirs;
pub mod finish;
mod flatpak;
pub mod gog;
pub mod journal;
mod launch;
mod menu;
mod remove;

pub use appimage::*;
pub use browser::*;
pub use dirs::*;
pub use flatpak::*;
pub use launch::*;
pub use menu::*;
pub use remove::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Open the downloaded file with the system's handler (installer, package manager UI).
    OpenFile,
    /// Make executable and move to the per-user applications folder.
    PlaceAppImage,
    /// Nothing to run: show the file in the downloads folder.
    Reveal,
    /// Ask Android's package installer to install the APK.
    AndroidInstaller,
    /// Nothing is downloaded by the store; the person runs this command. Only a last
    /// resort now: when there is no way to run it for them.
    ShowCommand,
    /// The store runs the plan's command itself. One that starts with `sudo` is run
    /// through the desktop's own password prompt instead.
    RunCommand,
    /// The store builds a package from the AUR and installs it, step by step, with
    /// nothing to answer on the way but the system's password (see `aur`).
    BuildFromAur,
    /// Put a website in the app list, to open in Longboard.
    WebApp,
    /// Have Flatpak install the app from Flathub.
    Flatpak,
    /// Have Flatpak install a downloaded `.flatpak` bundle.
    FlatpakBundle,
    /// Hand over to another store's own app (Steam, the Mac App Store), which does
    /// the installing. Nothing is downloaded by this store.
    OpenStore,
    /// Set a Windows installer up to run on Linux through Proton (see `winrun`).
    WindowsApp,
    /// Hand a torrent's link to a torrent client, which does the downloading.
    Torrent,
    /// Fetch a game's installer from GOG with the person's sign-in, and set it up
    /// (see `gog`).
    GogGame,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub action: Action,
    /// Label for the button: "Install", "Download", "Build from AUR".
    pub verb: String,
    /// What will happen, one short sentence per step.
    pub steps: Vec<String>,
    /// Terminal equivalent, for people who prefer it (and required for [`Action::ShowCommand`]).
    pub command: Option<String>,
}

/// Whether a file of this kind ("Portable archive · x86_64", as an option's label
/// says) is only fetched, not installed: its button says "Download" (see `plan`), and a
/// list's button for it says the same.
pub fn only_downloaded(label: &str) -> bool {
    let kind = label.split(" · ").next().unwrap_or(label);
    [Format::Ipa, Format::Archive, Format::Binary, Format::ApkBundle, Format::Torrent].iter().any(|f| f.label() == kind)
}

pub fn plan(asset: &Asset, info: &AssetInfo, p: &Platform) -> InstallPlan {
    let file = safe_file_name(&asset.name);
    let mut steps = vec![format!("Download {file}")];
    if checkable_digest(asset).is_some() {
        steps.push("Check it against the SHA-256 published with the release".to_string());
    }
    let (action, verb, command) = match info.format {
        Format::Apk => {
            steps.push("Android asks you to confirm the install".to_string());
            (Action::AndroidInstaller, "Install", None)
        }
        Format::Exe if p.runs_windows() => {
            steps.push(
                "The first time, Crumpet Store fetches what Windows programs need to run here (about 700 MB, and 2 GB of space)".to_string(),
            );
            steps.push("Crumpet Store runs the installer for you, in a folder of the app's own".to_string());
            steps.push("The app is added to your apps, and removing it removes everything it brought".to_string());
            (Action::WindowsApp, "Install", None)
        }
        Format::Exe | Format::Msi | Format::Msix => {
            steps.push("Windows opens the installer".to_string());
            (Action::OpenFile, "Install", None)
        }
        Format::Dmg | Format::MacPkg => {
            steps.push("macOS opens it; drag the app to Applications or follow the installer".to_string());
            (Action::OpenFile, "Install", None)
        }
        Format::Deb => {
            steps.push("Your software installer opens the package and asks for your password".to_string());
            (Action::OpenFile, "Install", Some(format!("sudo apt install ./{file}")))
        }
        Format::Rpm => {
            steps.push("Your software installer opens the package and asks for your password".to_string());
            let tool = match p.linux.as_ref().map(|l| l.family) {
                Some(LinuxFamily::Suse) => "zypper",
                _ => "dnf",
            };
            (Action::OpenFile, "Install", Some(format!("sudo {tool} install ./{file}")))
        }
        Format::PacmanPkg => {
            steps.push("Your system asks for your password, and pacman installs the package".to_string());
            (Action::OpenFile, "Install", Some(format!("sudo pacman -U ./{file}")))
        }
        Format::Flatpak => {
            steps.push("Flatpak installs the bundle for your user account; no password is needed".to_string());
            (Action::FlatpakBundle, "Install", Some(format!("flatpak install --user ./{file}")))
        }
        Format::FlathubApp => {
            return InstallPlan {
                action: Action::Flatpak,
                verb: "Install".to_string(),
                steps: vec![
                    "Flatpak downloads it from Flathub and checks it".to_string(),
                    "Your system may ask you to confirm".to_string(),
                    "From then on Flatpak keeps it up to date".to_string(),
                ],
                command: Some(format!("flatpak install flathub {}", asset.name)),
            };
        }
        Format::Snap => {
            steps.push("Install the snap".to_string());
            (Action::OpenFile, "Install", Some(format!("sudo snap install --dangerous ./{file}")))
        }
        Format::AppImage => {
            steps.push("Mark it executable and move it to ~/Applications".to_string());
            (Action::PlaceAppImage, "Install", None)
        }
        Format::Ipa => {
            steps.push("Hand it to your sideloading app (AltStore, SideStore, ...)".to_string());
            (Action::OpenFile, "Download", None)
        }
        Format::Archive | Format::Binary | Format::ApkBundle => {
            steps.push("Show it in your downloads folder; unpack and run it from there".to_string());
            (Action::Reveal, "Download", None)
        }
        Format::WebApp => {
            return InstallPlan {
                action: Action::WebApp,
                verb: if info.tv { "Add to this TV" } else { "Add to my apps" }.to_string(),
                steps: vec![
                    format!("Put {} among this device's apps", asset.name),
                    if info.tv {
                        "It opens in Longboard, a browser made for remotes".to_string()
                    } else {
                        "It opens in the browser you already use".to_string()
                    },
                    "Nothing is downloaded; remove it from your library at any time".to_string(),
                ],
                command: None,
            };
        }
        Format::RepoPackage => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            let linux = p.linux.as_ref();
            // Each asks no questions: the store cannot answer them.
            let (manager, command) = if linux.is_some_and(|l| l.pacman) {
                ("pacman", format!("sudo pacman -S --noconfirm --needed {name}"))
            } else if linux.is_some_and(|l| l.family == crate::platform::LinuxFamily::Suse) {
                ("zypper", format!("sudo zypper --non-interactive install {name}"))
            } else if linux.is_some_and(|l| l.rpm) {
                ("dnf", format!("sudo dnf install -y {name}"))
            } else {
                ("apt", format!("sudo apt-get install -y {name}"))
            };
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps: vec![
                    format!("{manager} downloads it from your system's repositories and checks its signature"),
                    "Your system asks for your password".to_string(),
                    format!("From then on {manager} keeps it up to date with the rest of the system"),
                ],
                command: Some(command),
            };
        }
        Format::GogGame => {
            let made_for = gog::parts_of(&asset.url).map(|(_, os)| os);
            let extra = gog::game_of(&asset.url).is_some();
            let last = match (made_for, p.os) {
                (Some("windows" | "linux"), crate::platform::Os::Linux) if extra => {
                    "It is put into the game it is for, which has to be installed here already"
                }
                (Some("windows"), crate::platform::Os::Linux) => {
                    "It is set up to run on Linux through Proton, in a folder of its own"
                }
                (Some("linux"), crate::platform::Os::Linux) => {
                    "It is unpacked into a folder of its own in your Applications folder"
                }
                _ => "The installer is opened, and installs the game as it would from GOG's website",
            };
            return InstallPlan {
                action: Action::GogGame,
                verb: "Install".to_string(),
                steps: vec![
                    "Crumpet Store fetches the game's installer from GOG, with your sign-in there".to_string(),
                    "Each file is checked against what GOG says it should be".to_string(),
                    last.to_string(),
                ],
                command: None,
            };
        }
        Format::StoreApp => {
            let scheme = asset.url.split("://").next().unwrap_or("");
            let (store, verb) = match scheme {
                "steam" if asset.url.starts_with("steam://install/") => ("Steam", "Install with Steam"),
                "steam" => ("Steam", "See it in Steam"),
                "macappstore" => ("the App Store", "Get on the App Store"),
                "ms-windows-store" => ("the Microsoft Store", "Get from the Microsoft Store"),
                "https" if asset.url.starts_with("https://www.gog.com/") => ("GOG's website", "Get it on GOG"),
                "https" if asset.url.starts_with("https://play.google.com/") => {
                    ("Google Play", "Get it on Google Play")
                }
                _ => ("its store's page", "Open its store page"),
            };
            return InstallPlan {
                action: Action::OpenStore,
                verb: verb.to_string(),
                steps: vec![
                    format!("Crumpet Store opens {store} on this app"),
                    "That store asks for anything it needs (an account, a payment) and installs it".to_string(),
                    "Crumpet Store downloads nothing itself".to_string(),
                ],
                command: None,
            };
        }
        Format::SnapStore => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps: vec![
                    "snapd downloads it from the Snap Store and checks its signature".to_string(),
                    "Your system asks for your password".to_string(),
                    "From then on snapd keeps it up to date by itself".to_string(),
                ],
                command: Some(format!("sudo snap install {name}")),
            };
        }
        Format::WingetPackage => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            return InstallPlan {
                action: Action::RunCommand,
                verb: "Install".to_string(),
                steps: vec![
                    "winget downloads the installer from its publisher and checks it".to_string(),
                    "Windows may ask you to confirm".to_string(),
                ],
                command: Some(format!(
                    "winget install --id {name} --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity"
                )),
            };
        }
        Format::Torrent => {
            return InstallPlan {
                action: Action::Torrent,
                verb: "Download".to_string(),
                steps: vec![
                    "The torrent client chosen in Settings takes it: Crumpet Store's own, unless you changed that"
                        .to_string(),
                    "It is downloaded from other people, and every piece is checked".to_string(),
                    "Nothing in it is opened or run by Crumpet Store".to_string(),
                ],
                command: None,
            };
        }
        Format::AurBuild => {
            let name = asset.name.split_whitespace().next().unwrap_or(&asset.name).to_string();
            // What a person would type, for those who would sooner do it themselves.
            let command = match p.linux.as_ref().and_then(|l| l.aur_helper.clone()) {
                Some(helper) => format!("{helper} -S {name}"),
                None => format!("git clone https://aur.archlinux.org/{name}.git && cd {name} && makepkg -si"),
            };
            steps = vec![
                "Crumpet Store fetches the build script, which another user wrote, from the AUR".to_string(),
                "It installs what the build needs, and your system asks for your password".to_string(),
                "It builds the package on this computer, which can take a while".to_string(),
                "It installs the package, and your system asks for your password again".to_string(),
            ];
            (Action::BuildFromAur, "Build and install", Some(command))
        }
    };
    InstallPlan { action, verb: verb.to_string(), steps, command }
}

/// The published SHA-256 for this file, if there is one the store can check.
pub fn checkable_digest(asset: &Asset) -> Option<&str> {
    let hex = asset.digest.as_deref()?.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

/// A file name that cannot escape the downloads folder, whatever the release calls it.
/// Copy a file out of the person's downloads folder to where an install expects
/// its download, and give its SHA-256. Refused for a file anywhere else: such an
/// address must never be a way to reach other files on the device.
fn copy_downloaded(from: &Path, to: &Path, dirs: &Dirs) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let no = || Error::Unsupported("That file is not in your downloads folder any more.".to_string());
    let inside = dirs.downloads.canonicalize().map_err(|_| no())?;
    let from = from.canonicalize().map_err(|_| no())?;
    if !from.starts_with(&inside) || !from.is_file() {
        return Err(no());
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Already where it is wanted (a torrent of one file): read, not copied onto itself.
    let same = to.canonicalize().is_ok_and(|to| to == from);
    let mut reader = std::fs::File::open(&from)?;
    let mut writer = if same { None } else { Some(std::fs::File::create(to)?) };
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        if let Some(writer) = writer.as_mut() {
            writer.write_all(&buffer[..read])?;
        }
    }
    Ok(crate::http::hex(&hash.finalize()))
}

pub fn safe_file_name(name: &str) -> String {
    let cleaned: String =
        name.chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "download".to_string()
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// One sentence for the UI.
    pub message: String,
    pub file: Option<PathBuf>,
    /// The store placed the app itself (AppImage), so deleting `file` uninstalls it.
    pub store_managed: bool,
    /// The Flatpak app a downloaded bundle became (`org.example.App`): Flatpak keeps it
    /// from here on, and this is the name it is started and removed by.
    pub flatpak_app: Option<String>,
}

/// Does this step fetch a file into the downloads folder? Package managers, Flatpak,
/// other stores and web apps do not: they have their own places, or none.
pub fn saves_a_file(action: &Action) -> bool {
    match action {
        // On Android an APK to install is a parcel in Crumpet Store's own folder (see
        // `parcel_folder`): there is no place to choose for it.
        Action::AndroidInstaller => !cfg!(target_os = "android"),
        Action::OpenFile | Action::PlaceAppImage | Action::Reveal | Action::WindowsApp => true,
        _ => false,
    }
}

/// Can this step finish with nobody there? Putting an AppImage in place, Flatpak, a
/// web app, and a command that needs no password can. An installer that opens, a
/// terminal, another store and anything run as administrator need the person.
pub fn unattended(plan: &InstallPlan) -> bool {
    match plan.action {
        Action::PlaceAppImage | Action::Flatpak | Action::FlatpakBundle | Action::WebApp => true,
        Action::RunCommand => {
            plan.command.as_deref().is_some_and(|command| command.split_whitespace().next() != Some("sudo"))
        }
        _ => false,
    }
}

/// The plan for a file the store would not install here: fetch it, check it, and show
/// where it was put. Nothing is run.
pub fn save_only() -> InstallPlan {
    InstallPlan {
        action: Action::Reveal,
        verb: "Download".to_string(),
        steps: vec!["Download the file".to_string(), "Show it in your downloads folder".to_string()],
        command: None,
    }
}

/// Carry out `plan` for `asset`. `open` is how files are handed to the system
/// ([`open_with_system`] in the app; a recorder in tests).
pub fn execute(
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    execute_accepting(plan, asset, http, dirs, open, &[], progress)
}

/// The same, where the person accepted these licence agreements (their keys, see
/// `agreements`): an install that would accept another for them stops instead.
pub fn execute_accepting(
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    journal::note(format!("Installing {} ({:?})", asset.name, plan.action)); // (not shown)
    let done = execute_step(plan, asset, http, dirs, open, accepted, progress);
    match &done {
        Ok(outcome) => journal::note(format!("Done: {}", outcome.message)), // (not shown)
        Err(e) => journal::note(format!("Failed: {e}")),                    // (not shown)
    }
    done
}

fn execute_step(
    plan: &InstallPlan,
    asset: &Asset,
    http: &dyn Http,
    dirs: &Dirs,
    open: &dyn Fn(&Path) -> Result<()>,
    accepted: &[String],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    if plan.action == Action::ShowCommand {
        let command = plan.command.clone().unwrap_or_default();
        return Ok(Outcome {
            message: format!("Run in a terminal: {command}"),
            file: None,
            store_managed: false,
            flatpak_app: None,
        });
    }
    if plan.action == Action::RunCommand {
        // The command is one this store built from a checked name: words, no quoting.
        let command = plan.command.clone().unwrap_or_default();
        let mut words = command.split_whitespace();
        let (program, rest): (PathBuf, Vec<&str>) = match words.next() {
            // "sudo" stands for "as administrator": the desktop's own prompt does that here.
            Some("sudo") => (dirs.elevate.clone(), words.collect()),
            Some(program) => (PathBuf::from(program), words.collect()),
            None => return Err(Error::Unsupported("There is nothing to run.".to_string())),
        };
        let what = rest.first().copied().unwrap_or("it");
        run_program(&program, &rest, if command.starts_with("sudo ") { what } else { "The installer" }, progress)?;
        return Ok(Outcome { message: "Installed.".to_string(), file: None, store_managed: false, flatpak_app: None });
    }
    if plan.action == Action::BuildFromAur {
        let name = asset.name.split_whitespace().next().unwrap_or(&asset.name);
        return aur::carry_out(&crate::os::RealHost, http, dirs, name, progress);
    }
    // A GOG game's installer for another system, only saved: fetched the same way.
    if plan.action == Action::Reveal && gog::parts_of(&asset.url).is_some() {
        return gog::carry_out(http, dirs, asset, open, accepted, true, progress);
    }
    if plan.action == Action::GogGame {
        return gog::carry_out(http, dirs, asset, open, accepted, false, progress);
    }

    if plan.action == Action::Torrent {
        // Only ever a magnet link this store wrote out itself (see `torrent`).
        if crate::torrent::from_magnet(&asset.url).is_none() {
            return Err(Error::Unsupported("That is not a torrent's link.".to_string()));
        }
        open(Path::new(&asset.url)).map_err(|e| {
            Error::Unsupported(format!(
                "No torrent client on this device took the link ({e}). Install one, then try again."
            ))
        })?;
        return Ok(Outcome {
            message: "Your torrent client is taking it from here.".to_string(),
            file: None,
            store_managed: false,
            flatpak_app: None,
        });
    }

    if plan.action == Action::OpenStore {
        if !store_link_ok(&asset.url) {
            return Err(Error::Unsupported(format!("Refusing to open \"{}\": not a store link", asset.url)));
        }
        open(Path::new(&asset.url))?;
        let store = if asset.url.starts_with("steam://") {
            "Steam"
        } else if asset.url.starts_with("macappstore://") {
            "The App Store"
        } else if asset.url.starts_with("ms-windows-store://") {
            "The Microsoft Store"
        } else if asset.url.starts_with("https://play.google.com/") {
            "Google Play"
        } else {
            "Your browser"
        };
        return Ok(Outcome {
            message: format!("{store} is taking it from here. Come back when it has finished."),
            file: None,
            store_managed: false,
            flatpak_app: None,
        });
    }

    if plan.action == Action::Flatpak {
        let id = asset.name.as_str();
        let install = |place: &[&str], what: &str, progress: &mut dyn FnMut(u64, Option<u64>) -> bool| {
            let mut args = vec!["install"];
            args.extend_from_slice(place);
            // Not "--noninteractive": that also silences how far it has got. Nothing
            // is asked all the same: every question is answered with yes.
            args.extend_from_slice(&["--assumeyes", "--or-update", "flathub", what]);
            run_flatpak(dirs, &args, progress)
        };
        let mut done = install(&[], id, progress);
        // An add-on Flathub has in several versions: Flatpak asks which, and with
        // nobody to answer, gives up. The one its app takes is asked for by its full
        // name. [The first one tried for real, in six versions, failed without this.]
        let mut what = id.to_string();
        let asked_which = "No ref chosen"; // (not shown)
        if matches!(&done, Err(Error::Unsupported(why)) if why.contains(asked_which)) {
            if let Some(version) = flatpak::add_on_to_install(dirs, id) {
                journal::note(format!("Flathub has several versions of it. Installing {version}.")); // (not shown)
                what = version;
                done = install(&[], &what, progress);
            }
        }
        let twice = "multiple installations"; // (not shown)
        match done {
            // Flathub is set up twice on this device, for everyone and for this person
            // alone (installing a Flatpak file for one person adds the second), and
            // Flatpak will not choose between them unasked. For this person, then:
            // that never needs a password.
            Err(Error::Unsupported(why)) if why.contains(twice) => install(&["--user"], &what, progress)?, // (not shown)
            done => done?,
        }
        // An add-on is not an app with an entry in the menu: its app uses it.
        let roots = &dirs.flatpak_roots;
        let add_on =
            crate::source::flathub::is_installed(roots, id) && !crate::source::flathub::can_be_started(roots, id);
        return Ok(Outcome {
            message: match add_on {
                true => "Installed from Flathub. The app it adds to will find it the next time it starts.",
                false => "Installed from Flathub. It is in your app menu.",
            }
            .to_string(),
            file: None,
            store_managed: false,
            flatpak_app: None,
        });
    }
    // On a computer or phone a web app is a shortcut to the site in the usual browser.
    if plan.action == Action::WebApp && !asset.info.as_ref().is_some_and(|info| info.tv) {
        // The site itself, whichever of its pages the app opens on.
        let host = asset.url.trim_start_matches("https://").split('/').next().unwrap_or_default();
        let entry = write_web_shortcut(dirs, &format!("web:{host}"), &asset.name, &asset.url)?;
        let how = match find_app_browser(dirs) {
            Some(_) => "It opens in a window of its own.",
            None => "It opens in your browser.",
        };
        return Ok(Outcome {
            message: format!("{} is among your apps. {how}", asset.name),
            file: Some(entry),
            store_managed: false,
            flatpak_app: None,
        });
    }
    if plan.action == Action::WebApp {
        // The site itself, whichever of its pages the app opens on.
        let host = asset.url.trim_start_matches("https://").split('/').next().unwrap_or_default();
        // The store installs Longboard itself before it gets here; this is for a caller
        // that did not.
        let longboard = find_longboard(dirs).ok_or_else(|| {
            Error::Unsupported(
                "Web apps open in Longboard, a browser for TVs, which is not on this device.".to_string(),
            )
        })?;
        let args = longboard.args(&[format!("--url={}", asset.url)]);
        let entry = write_menu_entry(dirs, &format!("web:{host}"), &asset.name, &longboard.program, &args, "Network;")?;
        // The site's own picture, not Longboard's, in the TV's list of apps.
        give_entry_its_picture(dirs, &format!("web:{host}"), &entry);
        return Ok(Outcome {
            message: format!("{} is in this TV's app list. It opens in Longboard.", asset.name),
            file: Some(entry),
            store_managed: false,
            flatpak_app: None,
        });
    }

    let folder = parcel_folder(plan, dirs);
    // Fetched under a name of its own, and given its real one only once it has been
    // checked: a file in the downloads folder is never one that failed its check,
    // and never takes the place of one the person already has there.
    let staged = staged_for(&folder, asset);
    journal::note(format!("Fetching {}", asset.url)); // (not shown)
    let actual = match asset.url.strip_prefix(crate::torrent::DOWNLOADED) {
        // A file a torrent brought, already on this device: copied from where it
        // lies, which must be the person's downloads folder and nowhere else.
        Some(lying) => copy_downloaded(Path::new(lying), &staged, dirs)?,
        // Paused (or stopped by the network), what has come is kept beside it, and
        // the next install of the same file carries on from there.
        None => http.download_resuming(&asset.url, &staged, progress)?,
    };
    let size = std::fs::metadata(&staged).map(|file| file.len()).unwrap_or(0);
    journal::note(format!("Fetched {size} bytes, SHA-256 {actual}")); // (not shown)
    let expected = checkable_digest(asset);
    match expected {
        Some(expected) => journal::note(format!("The source says SHA-256 {expected}")), // (not shown)
        None => journal::note("The source gives no checksum that can be checked"),      // (not shown)
    }
    if let Some(expected) = expected {
        if !expected.eq_ignore_ascii_case(&actual) {
            let _ = std::fs::remove_file(&staged);
            return Err(Error::DigestMismatch { expected: expected.to_string(), actual });
        }
    }
    let dest = free_name(&folder, &safe_file_name(&asset.name));
    if let Err(e) = std::fs::rename(&staged, &dest) {
        let _ = std::fs::remove_file(&staged);
        return Err(e.into());
    }
    journal::note(format!("to {}", dest.display())); // (not shown)
                                                     // Only claim what was done: a digest in a format we cannot check is not a check.
    let verified = if expected.is_some() { "Checksum verified. " } else { "" };

    match plan.action {
        Action::PlaceAppImage => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))?;
            }
            std::fs::create_dir_all(&dirs.applications)?;
            let target = dirs.applications.join(dest.file_name().unwrap_or_default());
            // rename() fails across filesystems; fall back to copy + delete.
            if std::fs::rename(&dest, &target).is_err() {
                std::fs::copy(&dest, &target)?;
                std::fs::remove_file(&dest)?;
            }
            Ok(Outcome {
                message: format!("{verified}Installed to {}", target.display()),
                file: Some(target),
                store_managed: true,
                flatpak_app: None,
            })
        }
        // A package for pacman: Arch has no installer that opens one, so pacman is
        // asked directly, through the password prompt. It brings in what the
        // package needs from the repositories.
        Action::OpenFile if dest.to_string_lossy().contains(".pkg.tar") => {
            // (not shown)
            let file = dest.to_string_lossy().into_owned();
            journal::note(format!("Installing {file} with pacman"));
            run_program(&dirs.elevate, &["pacman", "-U", "--noconfirm", &file], "pacman", progress)?;
            Ok(Outcome {
                message: format!("{verified}Installed."),
                file: Some(dest),
                store_managed: false,
                flatpak_app: None,
            })
        }
        Action::OpenFile => {
            // The download succeeded either way; a missing handler is not a failure.
            let message = match open(&dest) {
                Ok(()) => format!("{verified}Opened {} with your system installer", dest.display()),
                Err(_) => format!("{verified}Saved to {}. Open it to finish installing.", dest.display()),
            };
            Ok(Outcome { message, file: Some(dest), store_managed: false, flatpak_app: None })
        }
        Action::Reveal => {
            // Failing to open a file manager is not a failed download.
            let _ = open(&dirs.downloads);
            Ok(Outcome {
                message: format!("{verified}Saved to {}", dest.display()),
                file: Some(dest),
                store_managed: false,
                flatpak_app: None,
            })
        }
        // On Android, opening an APK installs it through Android's own installer, which
        // asks the person first; this returns once it is installed (see the app's
        // `android::install_apk`). Elsewhere (a preview of a phone on a computer) there
        // is no installer to hand it to.
        Action::AndroidInstaller if cfg!(target_os = "android") => {
            let installed = open(&dest);
            // The parcel has done its work (or will not): Android keeps its own copy.
            let _ = std::fs::remove_file(&dest);
            installed?;
            Ok(Outcome {
                message: format!("{verified}Installed."),
                file: None,
                store_managed: false,
                flatpak_app: None,
            })
        }
        Action::AndroidInstaller => Err(Error::Unsupported(format!(
            "{verified}Saved to {}. Only Android itself can install it.",
            dest.display()
        ))),
        Action::FlatpakBundle => {
            let file = dest.display().to_string();
            // A bundle can name a place to get its runtime from, and Flatpak adds that
            // as a lasting source, signatures unchecked where it gives no key, before
            // it asks anything, even when the install then fails. Only Flathub's own
            // is let through.
            if let Some(repo) = bundle_runtime_repo(&dest).filter(|repo| !FLATHUB_REPO_FILES.contains(&repo.as_str())) {
                let _ = std::fs::remove_file(&dest);
                return Err(Error::Unsupported(format!(
                    "{verified}This bundle would also add {repo} as a lasting place for Flatpak to install from, which Crumpet Store does not let a bundle do. Install it from its maker's Flatpak source instead, if you trust it."
                )));
            }
            let before = flatpak_app_ids(&dirs.flatpak_roots);
            // "--reinstall" so that installing again, or a newer version over an older
            // one, goes through: without it Flatpak refuses what is already installed.
            let args = ["install", "--user", "--noninteractive", "--reinstall", &file];
            let said = run_program_said(&dirs.flatpak, &args, "Flatpak", &dest.with_extension("log"), progress);
            // Whether or not it went through, the bundle has done its work.
            let _ = std::fs::remove_file(&dest);
            let said = said?;
            // Which app it was: Flatpak names it as it installs ("app/<id>/<arch>/<branch>").
            // Failing that, the one app that is there now and was not before.
            let flatpak_app = flatpak_app_named(&said).or_else(|| {
                let mut new = flatpak_app_ids(&dirs.flatpak_roots);
                new.retain(|id| !before.contains(id));
                (new.len() == 1).then(|| new.remove(0))
            });
            Ok(Outcome {
                message: format!("{verified}Installed with Flatpak. It is in your app menu."),
                file: None,
                store_managed: false,
                flatpak_app,
            })
        }
        Action::WindowsApp => {
            let launcher = crate::winrun::install(http, dirs, &asset.url, &dest, accepted, progress);
            // The installer has done its work, or could not: either way it is not kept.
            let _ = std::fs::remove_file(&dest);
            Ok(Outcome {
                message: format!("{verified}Set up to run through Proton."),
                file: Some(launcher?),
                store_managed: true,
                flatpak_app: None,
            })
        }
        Action::ShowCommand
        | Action::RunCommand
        | Action::BuildFromAur
        | Action::WebApp
        | Action::Flatpak
        | Action::Torrent
        | Action::GogGame
        | Action::OpenStore => unreachable!("handled above"), // (not shown)
    }
}

/// A `.torrent` file a source published with its SHA-256: fetched by Crumpet Store and
/// checked, before any torrent client is handed it. A client fetching it from the
/// address itself would take whatever is there. Gives the checked file, in Crumpet Store's
/// cache, and the magnet link it stands for (for a client that is given only links);
/// `None` where there is nothing to check (a magnet link, no checksum).
pub fn checked_torrent(http: &dyn Http, asset: &Asset, dirs: &Dirs) -> Result<Option<(PathBuf, String)>> {
    let Some(expected) = checkable_digest(asset) else { return Ok(None) };
    if !(asset.url.starts_with("https://") || asset.url.starts_with("http://")) {
        return Ok(None);
    }
    let folder = dirs.cache.join("torrents-checked"); // (not shown)
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(safe_file_name(&asset.name));
    let actual = http.download(&asset.url, &file, &mut |_, _| true)?;
    if !expected.eq_ignore_ascii_case(&actual) {
        let _ = std::fs::remove_file(&file);
        return Err(Error::DigestMismatch { expected: expected.to_string(), actual });
    }
    let torrent = std::fs::read(&file).map_err(Error::from).and_then(|bytes| crate::torrent::from_file(&bytes));
    match torrent {
        Ok(torrent) => Ok(Some((file, torrent.magnet()))),
        Err(e) => {
            let _ = std::fs::remove_file(&file);
            Err(e)
        }
    }
}

/// A name in `folder` that nothing has yet: `name` itself, or else "name (2).ext",
/// "name (3).ext" and so on, as a browser names a second download of one file.
/// Where a file is fetched to before it is checked: under a name of its own, the same
/// each time for the same address, so that a paused download is found again.
fn staged_for(folder: &Path, asset: &Asset) -> PathBuf {
    use sha2::{Digest, Sha256};
    let address = crate::http::hex(&Sha256::digest(asset.url.as_bytes()));
    folder.join(format!(".{}.{}.download", safe_file_name(&asset.name), &address[..12]))
}

/// Where the file for this install is fetched to. Most go to the downloads folder,
/// where the person finds them. Two are only parcels, kept in Crumpet Store's own folder and
/// thrown away afterwards: a Flatpak bundle (Flatpak copies the app out of it), and on
/// Android an APK about to be installed. The downloads folder there is storage other
/// apps may write to (on Android 7 to 10, any app allowed at shared storage), and a
/// file swapped between its check and Android's installer would be installed in its
/// place; nothing else can write where Crumpet Store keeps its own.
fn parcel_folder(plan: &InstallPlan, dirs: &Dirs) -> PathBuf {
    match plan.action {
        Action::FlatpakBundle => dirs.cache.join("bundles"),
        Action::AndroidInstaller if cfg!(target_os = "android") => dirs.cache.join("apks"), // (not shown)
        _ => dirs.downloads.clone(),
    }
}

/// Throw away the parcels left from before: Crumpet Store closed (or was closed) while one was
/// being fetched or installed, and nothing carries those on. Done once, at the start,
/// before anything is fetched. Only Crumpet Store's own two folders for them, and only files.
pub fn sweep_parcels(dirs: &Dirs) {
    for folder in [dirs.cache.join("bundles"), dirs.cache.join("apks")] {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// What a paused (or broken-off) download of this file has fetched so far: beside where
/// it is fetched to.
pub fn unfinished(plan: &InstallPlan, asset: &Asset, dirs: &Dirs) -> PathBuf {
    let folder = parcel_folder(plan, dirs);
    crate::http::resume_file(&staged_for(&folder, asset))
}

/// Throw that away, with what was kept about it: the person cancelled it.
pub fn discard_unfinished(plan: &InstallPlan, asset: &Asset, dirs: &Dirs) {
    let folder = parcel_folder(plan, dirs);
    crate::http::forget_resume(&staged_for(&folder, asset));
}

pub(crate) fn free_name(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    // "tool-1.0.tar.gz" is "tool-1.0 (2).tar.gz": the number goes before the ending,
    // which for an archive is two words long.
    let lower = name.to_ascii_lowercase();
    let long = [".pkg.tar.zst", ".pkg.tar.xz", ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"] // (not shown)
        .iter()
        .find(|ending| lower.ends_with(*ending) && lower.len() > ending.len());
    let at = match long {
        Some(ending) => Some(name.len() - ending.len()),
        None => name.rfind('.').filter(|at| *at > 0),
    };
    let (stem, ending) = match at {
        Some(at) => (&name[..at], &name[at..]),
        None => (name, ""),
    };
    (2..1000)
        .map(|n| folder.join(format!("{stem} ({n}){ending}")))
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .unwrap_or(first)
}

/// Where Flathub publishes the file that adds it as a source: a bundle may name these.
const FLATHUB_REPO_FILES: [&str; 2] =
    ["https://dl.flathub.org/repo/flathub.flatpakrepo", "https://flathub.org/repo/flathub.flatpakrepo"]; // (not shown)

/// The place a Flatpak bundle names for getting its runtime (`flatpak build-bundle
/// --runtime-repo`), read from the bundle's header. It is a GVariant dictionary at
/// the start of the file, where the key is followed, after padding, by the address.
pub(crate) fn bundle_runtime_repo(bundle: &Path) -> Option<String> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(bundle).ok()?.take(256 * 1024).read_to_end(&mut head).ok()?;
    let key = b"runtime-repo\0"; // (not shown)
    let at = head.windows(key.len()).position(|window| window == key)? + key.len();
    let rest = &head[at..];
    let start = rest.iter().position(|b| *b != 0)?;
    let end = rest[start..].iter().position(|b| *b == 0).map_or(rest.len(), |end| start + end);
    let repo = String::from_utf8_lossy(&rest[start..end]).trim().to_string();
    (!repo.is_empty()).then_some(repo)
}

#[cfg(test)]
mod tests;
