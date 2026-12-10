//! Building a package from the AUR, and telling which of the ones on this computer
//! have a newer version there.
//!
//! An AUR package is a build script. Crumpet Store does what a person would do at a terminal,
//! step by step, and asks nothing on the way: it fetches the script, installs what
//! the build needs, builds the package as the person (never as administrator), and
//! installs what was built. The two installs go through the system's password prompt.
//! What the script needs from the AUR itself is built first, in the same way.
//!
//! [Run for real on Arch Linux, through the app, with the password prompt answered:
//! a package with nothing missing, one that needed a package from the system's
//! repositories, one that needed another package from the AUR, and an update of an
//! older build. Not tried: a package that asks for a signing key the person does not
//! have (it fails at the build, with makepkg's own words in the log), and a build
//! that takes a long time or a great deal of room.]

use crate::error::{Error, Result};
use crate::http::Http;
use crate::install::journal;
use crate::install::Outcome;
use crate::os::{Host, Manager, Pending};
use std::path::Path;

const AUR: &str = "https://aur.archlinux.org";
/// How deep "needs something from the AUR, which needs something from the AUR" may go.
const DEEPEST: usize = 4;
/// The steps of one build, for the bar that shows how far it is.
const STEPS: u64 = 5;

/// The packages on this computer that its repositories do not carry (so, on Arch,
/// from the AUR or built by hand), with the versions installed.
pub fn foreign(host: &dyn Host) -> Vec<(String, String)> {
    let Ok(out) = host.run("pacman", &["-Qm"]) else { return Vec::new() };
    out.stdout
        .lines()
        .filter_map(|line| {
            let (name, version) = line.trim().split_once(' ')?;
            Some((name.to_string(), version.trim().to_string()))
        })
        .collect()
}

/// Which of `installed` are older than what the AUR has now. `newest` is the AUR's
/// version of each name it knows; pacman's own `vercmp` says which of two is newer.
pub fn pending(host: &dyn Host, installed: &[(String, String)], newest: &[(String, String)]) -> Vec<Pending> {
    installed
        .iter()
        .filter_map(|(name, have)| {
            let (_, there) = newest.iter().find(|(known, _)| known == name)?;
            let older = host.run("vercmp", &[have, there]).ok()?.stdout.trim() == "-1";
            older.then(|| Pending {
                name: name.clone(),
                from: have.clone(),
                to: there.clone(),
                // pacman is what has it installed; it is only brought up to date
                // another way (see `Build`).
                manager: Manager::Pacman,
                release: None,
            })
        })
        .collect()
}

/// What a build needs, from the `.SRCINFO` beside its script: to run, to build and to
/// test, for every processor and for this one. Only what reads as a package name,
/// with a version where one is given: the file is the script writer's, and a need
/// becomes a folder's name and a word handed to pacman.
pub fn needs(srcinfo: &str, arch: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in srcinfo.lines() {
        let Some((key, value)) = line.trim().split_once(" = ") else { continue };
        let kind = key.strip_suffix(&format!("_{arch}")).unwrap_or(key);
        let (wanted, value) = (matches!(kind, "depends" | "makedepends" | "checkdepends"), value.trim()); // (not shown)
        let named = crate::model::valid_key(crate::model::SourceKind::Aur, plain(value))
            && value.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+@<>=:~".contains(c)); // (not shown)
        if wanted && named && !found.iter().any(|known| known == value) {
            found.push(value.to_string());
        }
    }
    found
}

/// "libfoo>=1.2" is the package "libfoo".
fn plain(need: &str) -> &str {
    need.split(['<', '>', '=']).next().unwrap_or(need).trim()
}

/// A package file's package: "paru-bin-2.0-1-x86_64.pkg.tar.zst" is "paru-bin".
fn package_of(file: &str) -> String {
    let name = Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or(file);
    let mut parts: Vec<&str> = name.split('-').collect();
    parts.truncate(parts.len().saturating_sub(3));
    parts.join("-")
}

pub struct Build<'a> {
    pub host: &'a dyn Host,
    pub http: &'a dyn Http,
    /// A folder of Crumpet Store's own to build in.
    pub work: &'a Path,
    /// The program that asks for the password and runs a command as administrator.
    pub elevate: &'a str,
    /// The AUR's address; another one in tests.
    pub aur: &'a str,
    /// This computer's processor, as pacman names it ("x86_64").
    pub arch: &'a str,
}

/// Build and install the package an install plan names, on the computer `host` is.
pub fn carry_out(
    host: &dyn Host,
    http: &dyn Http,
    dirs: &crate::install::Dirs,
    name: &str,
    keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Outcome> {
    let elevate = dirs.elevate.to_string_lossy();
    Build::on(host, http, &dirs.cache.join("aur"), &elevate).package(name, keep_going)?;
    Ok(Outcome { message: "Built and installed.".to_string(), file: None, store_managed: false, flatpak_app: None })
}

impl<'a> Build<'a> {
    pub fn on(host: &'a dyn Host, http: &'a dyn Http, work: &'a Path, elevate: &'a str) -> Build<'a> {
        Build { host, http, work, elevate, aur: AUR, arch: std::env::consts::ARCH }
    }

    /// Build `name` and install it. `keep_going` is told how far it is, and stops the
    /// build between steps by answering no.
    pub fn package(&self, name: &str, keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<()> {
        if !crate::model::valid_key(crate::model::SourceKind::Aur, name) {
            return Err(Error::NotFound(format!("\"{name}\" is not an AUR package name")));
        }
        self.one(name, false, &mut vec![name.to_string()], keep_going)
    }

    fn one(
        &self,
        name: &str,
        needed_by_another: bool,
        chain: &mut Vec<String>,
        keep_going: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<()> {
        let mut step = |done: u64| match keep_going(done, Some(STEPS)) {
            true => Ok(()),
            false => Err(Error::Cancelled),
        };
        // 1. The build script, as the AUR hands it out: one archive, unpacked into a
        //    folder named after it.
        step(0)?;
        // A name that is a package's and nothing else: the folder it is built in is
        // emptied first, and must be one of Crumpet Store's own.
        let folder = self.work.join(name);
        if !crate::model::valid_key(crate::model::SourceKind::Aur, name) || folder.parent() != Some(self.work) {
            return Err(Error::NotFound(format!("\"{name}\" is not an AUR package name")));
        }
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(self.work)?;
        let archive = self.work.join(format!("{name}.tar.gz"));
        let from = format!("{}/cgit/aur.git/snapshot/{name}.tar.gz", self.aur);
        journal::note(format!("Fetching the build script from {from}"));
        let dir = folder.to_string_lossy().into_owned();
        let (packed, work) = (archive.to_string_lossy().into_owned(), self.work.to_string_lossy().into_owned());
        // The AUR makes the archive when it is first asked for, and now and then
        // hands over an empty one while it does: asked once more, a moment later.
        let mut unpacked = false;
        for attempt in 0..2 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            self.http
                .download(&from, &archive, &mut |_, _| true)
                .map_err(|e| Error::Unsupported(format!("The build script for {name} could not be fetched. {e}")))?;
            unpacked = self.host.run("tar", &["-xzf", &packed, "-C", &work]).is_ok_and(|out| out.code == 0);
            if unpacked {
                break;
            }
        }
        if !unpacked {
            return Err(Error::Unsupported(format!("The build script for {name} could not be unpacked.")));
        }
        // 2. What the build needs and this computer lacks.
        step(1)?;
        let srcinfo = self.host.read(&format!("{dir}/.SRCINFO")).unwrap_or_default();
        let all = needs(&srcinfo, self.arch);
        // "--" before the names: none of them is ever read as an option.
        let mut asked = vec!["-T", "--"];
        asked.extend(all.iter().map(String::as_str));
        let lacking: Vec<String> = match all.is_empty() {
            true => Vec::new(),
            false => self.host.run("pacman", &asked)?.stdout.lines().map(|l| l.trim().to_string()).collect(),
        };
        let mut from_system: Vec<&str> = Vec::new();
        for need in lacking.iter().filter(|need| !need.is_empty()) {
            // In the system's repositories, under this name or as something that provides it?
            let listed =
                self.host.run("pacman", &["-Sp", "--print-format", "%n", "--", need]).is_ok_and(|out| out.code == 0);
            if listed {
                from_system.push(need);
                continue;
            }
            // Else it is the AUR's too, and is built first.
            let other = plain(need).to_string();
            if chain.len() >= DEEPEST || chain.contains(&other) {
                return Err(Error::Unsupported(format!(
                    "{name} needs {other}, which could not be found for this computer."
                )));
            }
            journal::note(format!("{name} needs {other}, which is also from the AUR. Building that first."));
            chain.push(other.clone());
            self.one(&other, true, chain, &mut |_, _| keep_going(1, Some(STEPS)))?;
            chain.pop();
        }
        let mut step = |done: u64| match keep_going(done, Some(STEPS)) {
            true => Ok(()),
            false => Err(Error::Cancelled),
        };
        if !from_system.is_empty() {
            journal::note(format!("Installing what the build needs: {}", from_system.join(", ")));
            let mut args = vec!["pacman", "-S", "--asdeps", "--needed", "--noconfirm", "--"];
            args.extend(from_system.iter().copied());
            self.as_administrator(&args, &format!("What {name} needs could not be installed."))?;
        }
        // 3. The build, as the person: makepkg refuses to run as administrator.
        step(2)?;
        journal::note(format!("Building {name}. This can take a while."));
        let out = format!("PKGDEST={dir}");
        // What the build says is kept in the log, and looked over for the one
        // failure that has a plain reason: a signature by a key not known here.
        let mut unknown_key = None;
        let built = self.host.stream("env", &["-C", &dir, &out, "makepkg", "-f", "--noconfirm"], &mut |line| {
            journal::note(line);
            // "... FAILED (unknown public key 3FEF9748469ADBE15DA7CA80AC2D62742012EA22)"
            if let Some((_, rest)) = line.split_once("unknown public key ") {
                // (not shown)
                let key: String = rest.chars().take_while(char::is_ascii_hexdigit).take(40).collect();
                unknown_key = Some(key);
            }
        })?;
        if built != 0 {
            return Err(Error::Unsupported(match unknown_key {
                Some(key) => format!(
                    "{name} could not be built: its files are signed with a key this computer does not know ({key}). Crumpet Store adds no signing keys by itself. The package's page on the AUR usually says how to add it."
                ),
                None => format!("{name} could not be built. The install log shows what the build said."),
            }));
        }
        // 4. What it made. One script can make several packages; only the one asked
        //    for is installed, and never the ones that only help find faults.
        step(3)?;
        let listed = self.host.run("env", &["-C", &dir, &out, "makepkg", "--packagelist"])?.stdout;
        let all: Vec<&str> = listed.lines().map(str::trim).filter(|file| !file.is_empty()).collect();
        let mut files: Vec<&str> = all.iter().copied().filter(|file| package_of(file) == name).collect();
        if files.is_empty() {
            files = all.iter().copied().filter(|file| !package_of(file).ends_with("-debug")).collect();
            // (not shown)
        }
        if files.is_empty() {
            return Err(Error::Unsupported(format!("Building {name} made no package to install.")));
        }
        // 5. Installing it.
        step(4)?;
        journal::note(format!("Installing {}", files.join(", ")));
        let mut args = vec!["pacman", "-U", "--noconfirm"];
        if needed_by_another {
            args.push("--asdeps");
        }
        args.push("--");
        args.extend(files.iter().copied());
        self.as_administrator(&args, &format!("{name} was built, but could not be installed."))?;
        let _ = std::fs::remove_dir_all(&folder);
        step(5)
    }

    /// Run a command through the password prompt. Turning the prompt away is the
    /// person saying no, not a failure.
    fn as_administrator(&self, args: &[&str], failed: &str) -> Result<()> {
        match self.host.stream(self.elevate, args, &mut |line| journal::note(line))? {
            0 => Ok(()),
            // pkexec: 126 when the person dismissed the prompt, 127 when not allowed.
            126 | 127 => Err(Error::Cancelled),
            _ => Err(Error::Unsupported(format!("{failed} The install log shows what pacman said."))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::FakeHost;

    /// An AUR that hands out any build script asked for, as an empty file.
    struct Hands;
    impl Http for Hands {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            std::fs::write(dest, "")?;
            Ok(String::new())
        }
    }

    fn work(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bilby-aur-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn packages_older_than_the_aurs_have_an_update_waiting() {
        let host = FakeHost::default()
            .command("pacman -Qm", 0, "paru-bin 2.0.3-1\nlumen-bin 0.19.2-1\nmine 1-1\n")
            .command("vercmp 2.0.3-1 2.0.4-1", 0, "-1\n")
            .command("vercmp 0.19.2-1 0.19.2-1", 0, "0\n");
        let have = foreign(&host);
        assert_eq!(have.len(), 3);
        let there = [("paru-bin", "2.0.4-1"), ("lumen-bin", "0.19.2-1")].map(|(n, v)| (n.to_string(), v.to_string()));
        // One is older; one is the same; one the AUR has never heard of.
        let waiting = pending(&host, &have, &there);
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            (waiting[0].name.as_str(), waiting[0].from.as_str(), waiting[0].to.as_str()),
            ("paru-bin", "2.0.3-1", "2.0.4-1")
        );
    }

    #[test]
    fn what_a_build_needs_is_read_for_this_processor() {
        let srcinfo = "pkgbase = lumen\n\tdepends = gtk4\n\tdepends = libfoo>=1.2\n\tmakedepends = cargo\n\tdepends_x86_64 = lib32-thing\n\tdepends_aarch64 = other\n\toptdepends = extras: more\n\npkgname = lumen\n\tdepends = gtk4\n";
        assert_eq!(needs(srcinfo, "x86_64"), ["gtk4", "libfoo>=1.2", "cargo", "lib32-thing"]);
        assert_eq!(plain("libfoo>=1.2"), "libfoo");
        // A script's writer cannot name a folder outside Crumpet Store's, nor an option.
        let hostile = "depends = ../../../.config\ndepends = /home\ndepends = .hidden\ndepends = $(rm -rf ~)\ndepends = foo bar\nmakedepends = python>=3:3.12-1\n";
        assert_eq!(needs(hostile, "x86_64"), ["python>=3:3.12-1"]);
        assert_eq!(package_of("/w/lumen/paru-bin-2.0.4-1-x86_64.pkg.tar.zst"), "paru-bin");
    }

    // (The commands are compared as written, with the paths of a Unix system: the
    // only kind this ever runs on.)
    #[cfg(unix)]
    #[test]
    fn a_package_is_fetched_built_and_installed_without_a_question() {
        let dir = work("build");
        let at = |rest: &str| format!("{}/{rest}", dir.display());
        let host = FakeHost::default()
            .command(&format!("tar -xzf {} -C {}", at("lumen.tar.gz"), dir.display()), 0, "")
            .file(&at("lumen/.SRCINFO"), "depends = gtk4\nmakedepends = cargo\n")
            // gtk4 is here already; cargo is not, and the repositories have it.
            .command("pacman -T -- gtk4 cargo", 127, "cargo\n")
            .command("pacman -Sp --print-format %n -- cargo", 0, "rust\n")
            .command(
                &format!("env -C {0} PKGDEST={0} makepkg --packagelist", at("lumen")),
                0,
                &format!(
                    "{0}\n{1}\n",
                    at("lumen/lumen-1.0-1-x86_64.pkg.tar.zst"),
                    at("lumen/lumen-debug-1.0-1-x86_64.pkg.tar.zst")
                ),
            );
        let mut steps = Vec::new();
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        build
            .package("lumen", &mut |done, _| {
                steps.push(done);
                true
            })
            .unwrap();
        assert_eq!(
            *host.streamed.lock().unwrap(),
            [
                "pkexec pacman -S --asdeps --needed --noconfirm -- cargo".to_string(),
                format!("env -C {0} PKGDEST={0} makepkg -f --noconfirm", at("lumen")),
                format!("pkexec pacman -U --noconfirm -- {}", at("lumen/lumen-1.0-1-x86_64.pkg.tar.zst")),
            ],
            "the build itself is never run as administrator, and the debug package is left"
        );
        assert_eq!(steps, [0, 1, 2, 3, 4, 5]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // (The commands are compared as written, with the paths of a Unix system: the
    // only kind this ever runs on.)
    #[cfg(unix)]
    #[test]
    fn stopping_or_a_failed_build_installs_nothing() {
        let dir = work("stop");
        let at = |rest: &str| format!("{}/{rest}", dir.display());
        let tar = format!("tar -xzf {} -C {}", at("lumen.tar.gz"), dir.display());
        // Stopped before the build: nothing was run at all.
        let host = FakeHost::default().command(&tar, 0, "");
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        assert!(matches!(build.package("lumen", &mut |done, _| done < 2), Err(Error::Cancelled)));
        assert!(host.streamed.lock().unwrap().is_empty());
        // (An archive that will not unpack is fetched once more before giving up.)
        let host = FakeHost::default().command(&tar, 1, "");
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        let said = build.package("lumen", &mut |_, _| true).unwrap_err().to_string();
        assert_eq!(said, "The build script for lumen could not be unpacked.");
        // A build that fails says so, and pacman is never asked to install.
        let host = FakeHost { install_code: 1, ..FakeHost::default().command(&tar, 0, "") };
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        let said = build.package("lumen", &mut |_, _| true).unwrap_err().to_string();
        assert!(said.contains("lumen could not be built"), "{said}");
        assert_eq!(host.streamed.lock().unwrap().len(), 1);
        // One that stops at a signature by a key not known here says that, and which key.
        let signed = "    lumen-1.0.tar.gz ... FAILED (unknown public key 3FEF9748469ADBE1)".to_string();
        let host =
            FakeHost { install_code: 1, install_lines: vec![signed], ..FakeHost::default().command(&tar, 0, "") };
        let build =
            Build { host: &host, http: &Hands, work: &dir, elevate: "pkexec", aur: "https://aur.test", arch: "x86_64" };
        let said = build.package("lumen", &mut |_, _| true).unwrap_err().to_string();
        assert!(said.contains("a key this computer does not know (3FEF9748469ADBE1)"), "{said}");
        assert!(build.package("../etc", &mut |_, _| true).is_err(), "only a package's name is ever put in a path");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
