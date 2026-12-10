//! The operating system itself: what it is, whether it has updates waiting, and
//! installing them.
//!
//! Everything goes through the system's own package manager, the way a person would do
//! it in a terminal. Checking never needs a password; installing asks for one through
//! the desktop's own prompt (`pkexec`). All access to the machine goes through [`Host`],
//! so the demo and the tests run the same code against a made-up machine and can never
//! change a real one.
//!
//! | System | Check | Install |
//! | --- | --- | --- |
//! | pacman | `checkupdates` if installed, else `pacman -Qu` | `pacman -Syu --noconfirm` |
//! | apt | `apt-get -s --with-new-pkgs upgrade` | `apt-get update`, then `apt-get -y upgrade` |
//! | dnf | `dnf check-update` | `dnf -y upgrade --refresh` |
//! | zypper | `zypper -x list-updates` | `zypper update`; `dist-upgrade` on Tumbleweed |
//! | Flatpak | `flatpak remote-ls --updates` | `flatpak update -y` |
//! | firmware (fwupd) | `fwupdmgr get-updates --json` | `fwupdmgr update -y` |
//! | Windows, macOS | not checked | opens the system's own update page |
//!
//! One app can be updated by itself ([`update_one`]) where that leaves the system
//! sound: Flatpak, apt and dnf. pacman's packages are only updated all together.

use crate::error::{Error, Result};
use crate::model::human_size;
use crate::platform::{Os, Platform};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// What a command printed and how it ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub code: i32,
    pub stdout: String,
}

/// The machine, as far as this module needs it.
pub trait Host: Send + Sync {
    fn read(&self, path: &str) -> Option<String>;
    fn exists(&self, path: &str) -> bool;
    /// When the file last changed, in seconds since 1970.
    fn modified(&self, path: &str) -> Option<u64>;
    fn env(&self, name: &str) -> Option<String>;
    /// Is this program installed?
    fn has(&self, program: &str) -> bool;
    /// Run a program to the end and collect what it printed.
    fn run(&self, program: &str, args: &[&str]) -> Result<Output>;
    /// The same, for a question that is not worth waiting long for: given up on
    /// after `seconds`.
    fn run_briefly(&self, program: &str, args: &[&str], seconds: u64) -> Result<Output> {
        let _ = seconds;
        self.run(program, args)
    }
    /// Run a program, passing on each line as it is printed. Returns its exit code.
    fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> Result<i32>;
}

/// The computer the store is running on.
pub struct RealHost;

impl Host for RealHost {
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read(path).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn exists(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }

    fn modified(&self, path: &str) -> Option<u64> {
        let changed = std::fs::metadata(path).ok()?.modified().ok()?;
        Some(changed.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs())
    }

    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    }

    fn has(&self, program: &str) -> bool {
        let Some(path) = std::env::var_os("PATH") else { return false };
        std::env::split_paths(&path).any(|dir| dir.join(program).is_file())
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<Output> {
        run_within(program, args, RUN_LIMIT)
    }

    fn run_briefly(&self, program: &str, args: &[&str], seconds: u64) -> Result<Output> {
        run_within(program, args, std::time::Duration::from_secs(seconds))
    }

    fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> Result<i32> {
        let mut child = Command::new(program)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        // Errors are read on their own thread so a chatty tool cannot stall on a full pipe.
        let errors = child.stderr.take().map(|pipe| {
            std::thread::spawn(move || BufReader::new(pipe).lines().map_while(|l| l.ok()).collect::<Vec<String>>())
        });
        if let Some(pipe) = child.stdout.take() {
            for text in BufReader::new(pipe).lines().map_while(|l| l.ok()) {
                line(&text);
            }
        }
        for text in errors.and_then(|thread| thread.join().ok()).unwrap_or_default() {
            line(&text);
        }
        Ok(child.wait()?.code().unwrap_or(-1))
    }
}

/// How long a tool asked a question (is there an update, what is installed) has to
/// answer. Long enough for one that first refreshes its lists over the network; a tool
/// stuck behind another's lock, or on a network that never answers, is stopped, and
/// the check says so instead of never finishing.
const RUN_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);

/// Run a tool and read its answer, stopping it when it takes longer than `limit`.
fn run_within(program: &str, args: &[&str], limit: std::time::Duration) -> Result<Output> {
    use std::io::Read;
    // Tools are asked to answer in English so their output can be read.
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // Read as it comes, on a thread of its own, so a long answer cannot fill the pipe
    // and stall the tool while it is waited for.
    let pipe = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut text);
        }
        text
    });
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Unsupported(format!("{program} did not answer in time, and was stopped.")));
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    let stdout = reader.join().unwrap_or_default();
    Ok(Output { code: status.code().unwrap_or(-1), stdout: String::from_utf8_lossy(&stdout).into_owned() })
}

/// A made-up machine: files and command results given up front. Used by the demo and by
/// tests. After any command passed to [`Host::stream`] has run, the commands named in
/// `after_update` answer with their second result, as a machine would after updating.
#[derive(Default)]
pub struct FakeHost {
    pub files: HashMap<String, String>,
    pub modified: HashMap<String, u64>,
    pub env: HashMap<String, String>,
    pub programs: Vec<String>,
    /// Results by the whole command line, e.g. `"pacman -Qu"`.
    pub commands: HashMap<String, Output>,
    pub after_update: HashMap<String, Output>,
    /// What an install prints, and the code it ends with.
    pub install_lines: Vec<String>,
    pub install_code: i32,
    /// Every command line that was streamed, in order.
    pub streamed: Mutex<Vec<String>>,
}

impl FakeHost {
    pub fn file(mut self, path: &str, text: &str) -> Self {
        self.files.insert(path.to_string(), text.to_string());
        self
    }

    pub fn program(mut self, name: &str) -> Self {
        self.programs.push(name.to_string());
        self
    }

    pub fn command(mut self, line: &str, code: i32, stdout: &str) -> Self {
        self.commands.insert(line.to_string(), Output { code, stdout: stdout.to_string() });
        self
    }

    /// What `line` answers once an update has been installed.
    pub fn then(mut self, line: &str, code: i32, stdout: &str) -> Self {
        self.after_update.insert(line.to_string(), Output { code, stdout: stdout.to_string() });
        self
    }

    pub fn var(mut self, name: &str, value: &str) -> Self {
        self.env.insert(name.to_string(), value.to_string());
        self
    }
}

fn command_line(program: &str, args: &[&str]) -> String {
    std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>().join(" ")
}

impl Host for FakeHost {
    fn read(&self, path: &str) -> Option<String> {
        self.files.get(path).cloned()
    }

    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    fn modified(&self, path: &str) -> Option<u64> {
        self.modified.get(path).copied()
    }

    fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }

    fn has(&self, program: &str) -> bool {
        self.programs.iter().any(|p| p == program)
    }

    fn run(&self, program: &str, args: &[&str]) -> Result<Output> {
        let line = command_line(program, args);
        // What a tool answers after an update is what it answers once *its* update has
        // run: updating the packages leaves the firmware waiting, and the other way.
        // (`checkupdates` asks for pacman.)
        let tool = if program == "checkupdates" { "pacman" } else { program }; // (not shown)
        if self.streamed.lock().unwrap().iter().any(|ran| ran.split_whitespace().any(|word| word == tool)) {
            if let Some(out) = self.after_update.get(&line) {
                return Ok(out.clone());
            }
        }
        self.commands.get(&line).cloned().ok_or_else(|| Error::NotFound(format!("{line}: no such command here")))
    }

    fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> Result<i32> {
        self.streamed.lock().unwrap().push(command_line(program, args));
        for text in &self.install_lines {
            line(text);
        }
        Ok(self.install_code)
    }
}

// ---- what the system is ----------------------------------------------------------

/// One line of the information table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub name: &'static str,
    pub value: String,
}

/// The system's own page for updates, where the store cannot install them itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub label: &'static str,
    /// Handed to the system to open.
    pub target: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// "Ubuntu 24.04.1 LTS"
    pub name: String,
    /// The line under the name: "Linux 6.8.0 · x86_64".
    pub tagline: String,
    pub facts: Vec<Fact>,
    /// The package managers whose updates the store checks and installs here.
    pub managers: Vec<Manager>,
    pub handoff: Option<Handoff>,
    /// Why updates cannot be handled here, when they cannot.
    pub note: String,
    /// A rolling openSUSE (Tumbleweed, Slowroll), which is moved on as a whole.
    pub rolling: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Manager {
    Pacman,
    Apt,
    Dnf,
    /// openSUSE's.
    Zypper,
    /// A system that is one whole image (Fedora Atomic and those built on it).
    RpmOstree,
    Flatpak,
    /// The firmware of the device and of what is plugged into it, through fwupd.
    Firmware,
}

impl Manager {
    /// Does updating through it show the system's password prompt? Then it waits for
    /// the person: nothing that asks is started while nobody is there.
    pub fn asks_for_password(self) -> bool {
        // (fwupd asks through the desktop's prompt itself, and firmware is never
        // changed while nobody is there: it may restart the device.)
        matches!(self, Manager::Pacman | Manager::Apt | Manager::Dnf | Manager::Zypper | Manager::Firmware)
    }

    pub fn label(self) -> &'static str {
        match self {
            Manager::Pacman => "pacman",
            Manager::Apt => "apt",
            Manager::Dnf => "dnf",
            Manager::Zypper => "zypper",
            Manager::RpmOstree => "rpm-ostree",
            Manager::Flatpak => "Flatpak",
            Manager::Firmware => "fwupd",
        }
    }
}

/// A value from an `os-release` file, without its quotes.
fn os_release_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.strip_prefix(key)?.strip_prefix('=')?;
        let value = value.trim().trim_matches('"').trim_matches('\'');
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn first_line(text: Option<String>) -> Option<String> {
    text.and_then(|t| t.lines().next().map(|l| l.trim().to_string())).filter(|l| !l.is_empty())
}

/// "8 × Example Processor 5600" from `/proc/cpuinfo`.
fn processor(cpuinfo: &str) -> Option<String> {
    let value = |line: &str| line.split_once(':').map(|(_, v)| v.split_whitespace().collect::<Vec<_>>().join(" "));
    let threads = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    let model = cpuinfo
        .lines()
        .find(|l| l.starts_with("model name") || l.starts_with("Model") || l.starts_with("Hardware")) // (not shown)
        .and_then(value)?;
    Some(if threads > 1 { format!("{threads} × {model}") } else { model })
}

/// "16 GB" from `/proc/meminfo`, rounded as it is sold.
fn memory(meminfo: &str) -> Option<String> {
    let kb: u64 = meminfo.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.split_whitespace().next()?.parse().ok()?;
    let gb = kb as f64 / 1_048_576.0;
    Some(if gb >= 1.0 { format!("{} GB", gb.ceil() as u64) } else { format!("{} MB", kb / 1024) })
}

/// "212.4 GB free of 465.6 GB" from `df -Pk /`.
fn storage(df: &str) -> Option<String> {
    let fields: Vec<&str> = df.lines().nth(1)?.split_whitespace().collect();
    let (total, free): (u64, u64) = (fields.get(1)?.parse().ok()?, fields.get(3)?.parse().ok()?);
    Some(format!("{} free of {}", human_size(free * 1024), human_size(total * 1024)))
}

fn desktop(host: &dyn Host) -> Option<String> {
    let name = host.env("XDG_CURRENT_DESKTOP")?.replace(':', ", ");
    Some(match host.env("XDG_SESSION_TYPE").as_deref() {
        Some("wayland") => format!("{name} (Wayland)"),
        Some("x11") => format!("{name} (X11)"),
        _ => name,
    })
}

/// Describe the system. Nothing here touches the network.
pub fn describe(host: &dyn Host, platform: &Platform) -> Report {
    let mut report = Report { name: platform.os_name.clone(), ..Report::default() };
    let mut fact = |name: &'static str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            report.facts.push(Fact { name, value });
        }
    };
    let arch = platform.arch.label().to_string();
    let mut kernel = None;
    match platform.os {
        Os::Linux => {
            let release = host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release")).unwrap_or_default();
            let pretty = os_release_value(&release, "PRETTY_NAME");
            // A rolling distribution has no version: it is always the newest there is.
            let rolling = os_release_value(&release, "BUILD_ID").as_deref() == Some("rolling");
            let version = os_release_value(&release, "VERSION")
                .or_else(|| os_release_value(&release, "VERSION_ID"))
                .or_else(|| rolling.then(|| "Rolling release: always the newest".to_string()));
            kernel = first_line(host.read("/proc/sys/kernel/osrelease"));
            fact("Operating system", pretty.clone().or_else(|| Some(platform.os_name.clone())));
            fact("Version", version);
            fact("Supported until", os_release_value(&release, "SUPPORT_END"));
            fact("Linux kernel", kernel.clone());
            fact("Processor type", Some(arch.clone()));
            fact("Desktop", desktop(host));
            fact("Processor", host.read("/proc/cpuinfo").as_deref().and_then(processor));
            fact("Memory", host.read("/proc/meminfo").as_deref().and_then(memory));
            fact("Storage", host.run("df", &["-Pk", "/"]).ok().and_then(|out| storage(&out.stdout)));
            fact("Device name", first_line(host.read("/proc/sys/kernel/hostname")));
            if let Some(pretty) = pretty {
                report.name = pretty;
            }
        }
        Os::Windows => {
            // "Microsoft Windows [Version 10.0.22631.4460]"
            let version = host.run("cmd", &["/C", "ver"]).ok().and_then(|out| {
                let text = out.stdout.trim().to_string();
                text.split_once("[Version ").map(|(_, v)| v.trim_end_matches(']').to_string())
            });
            fact("Operating system", Some(platform.os_name.clone()));
            fact("Version", version);
            fact("Processor type", Some(arch.clone()));
            fact("Processor", host.env("PROCESSOR_IDENTIFIER"));
            fact("Device name", host.env("COMPUTERNAME"));
        }
        Os::MacOs => {
            let ask = |program: &str, args: &[&str]| first_line(host.run(program, args).ok().map(|out| out.stdout));
            let version = ask("sw_vers", &["-productVersion"]);
            if let Some(version) = &version {
                report.name = format!("macOS {version}");
            }
            let bytes = ask("sysctl", &["-n", "hw.memsize"]).and_then(|t| t.parse::<u64>().ok());
            fact("Operating system", Some("macOS".to_string()));
            fact("Version", version);
            fact("Build", ask("sw_vers", &["-buildVersion"]));
            fact("Processor type", Some(arch.clone()));
            fact("Processor", ask("sysctl", &["-n", "machdep.cpu.brand_string"]));
            fact("Memory", bytes.map(|b| format!("{} GB", b / 1_073_741_824)));
        }
        Os::Android | Os::Ios => {
            fact("Operating system", Some(platform.os_name.clone()));
            fact("Processor type", Some(arch.clone()));
        }
    }
    report.tagline = match kernel {
        Some(kernel) => format!("Linux {kernel}  ·  {arch}"),
        None => arch,
    };

    match platform.os {
        Os::Linux => {
            let linux = platform.linux.as_ref();
            // An image-based system (Fedora Atomic, SteamOS) replaces itself as a whole;
            // its package manager must not be used to update it.
            let image = host.exists("/run/ostree-booted") || host.has("steamos-update");
            if !image {
                if linux.is_some_and(|l| l.pacman) && host.has("pacman") {
                    report.managers.push(Manager::Pacman);
                }
                if linux.is_some_and(|l| l.dpkg) && host.has("apt-get") {
                    report.managers.push(Manager::Apt);
                }
                if linux.is_some_and(|l| l.rpm) && host.has("dnf") {
                    report.managers.push(Manager::Dnf);
                }
                // openSUSE (which may have dnf beside it, but is looked after with zypper).
                // Only where the system says it is one: zypper can be installed on
                // Fedora too, with nothing behind it.
                let about =
                    host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release")).unwrap_or_default();
                let id = os_release_value(&about, "ID").unwrap_or_default();
                let like = os_release_value(&about, "ID_LIKE").unwrap_or_default();
                let suse = id.contains("suse") || like.contains("suse"); // (not shown)
                if suse && linux.is_some_and(|l| l.rpm) && host.has("zypper") && !host.has("transactional-update") {
                    report.managers.retain(|manager| *manager != Manager::Dnf);
                    report.managers.push(Manager::Zypper);
                    // Tumbleweed and Slowroll move as a whole: see `update_commands`.
                    report.rolling = id.contains("tumbleweed") || id.contains("slowroll");
                    // (not shown)
                }
            }
            // One that is built with rpm-ostree is updated with it: the new image is
            // fetched beside the running one and takes over at the next start.
            let ostree = image && host.exists("/run/ostree-booted") && host.has("rpm-ostree");
            if ostree {
                report.managers.push(Manager::RpmOstree);
            }
            if host.has("flatpak") {
                report.managers.push(Manager::Flatpak);
            }
            // Firmware, on any kind of system that has fwupd.
            if host.has("fwupdmgr") {
                report.managers.push(Manager::Firmware);
            }
            if ostree {
                report.note =
                    "This system updates as one whole image. Crumpet Store fetches the new one; it takes over \
                               the next time this device starts."
                        .to_string();
            } else if image {
                report.note = "This system updates as one whole image. Use its own updater for the system itself; \
                               apps from Flathub are updated here."
                    .to_string();
            } else if report.managers.iter().all(|m| matches!(m, Manager::Flatpak | Manager::Firmware)) {
                report.note = "Crumpet Store does not know how to update this kind of Linux yet. Use its own updater."
                    .to_string();
            }
        }
        Os::Windows => {
            report.handoff = Some(Handoff { label: "Open Windows Update", target: "ms-settings:windowsupdate" });
            report.note = "Windows updates itself. Windows Update shows what is waiting.".to_string();
        }
        Os::MacOs => {
            report.handoff = Some(Handoff {
                label: "Open Software Update",
                target: "x-apple.systempreferences:com.apple.preferences.softwareupdate",
            });
            report.note = "macOS updates itself. Software Update shows what is waiting.".to_string();
        }
        Os::Android | Os::Ios => {
            report.note = "System updates are in this device's own Settings.".to_string();
        }
    }
    let names: Vec<&str> = report.managers.iter().map(|m| m.label()).collect();
    if !names.is_empty() {
        report.facts.push(Fact { name: "Updates through", value: names.join(", ") });
    }
    report
}

// ---- updates -----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub name: String,
    /// Installed version; empty when the tool does not say.
    pub from: String,
    pub to: String,
    pub manager: Manager,
    /// Set when this is a whole new release of the system rather than an update to the
    /// one in use: where the system moves to in order to get it.
    pub release: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Check {
    pub pending: Vec<Pending>,
    /// Something already installed only takes effect after a restart.
    pub restart_needed: bool,
    /// Managers that could not be asked, in words.
    pub problems: Vec<String>,
    /// When the list of available packages was last fetched, where checking relies on
    /// it (apt, and pacman without `checkupdates`).
    pub lists_fetched: Option<u64>,
    /// A whole new release of the system is out, by its own word, where Crumpet Store does not
    /// move to it itself: its name ("24.04.5 LTS").
    pub newer_release: Option<String>,
    /// An update of the system is being installed right now, by whoever started it:
    /// one begun before Crumpet Store was closed and opened again, say.
    pub installing: bool,
}

/// `name old -> new`, as `checkupdates` and `pacman -Qu` print.
fn parse_pacman(text: &str) -> Vec<Pending> {
    let parse = |line: &str| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        match fields.as_slice() {
            // Packages the person told pacman to hold back are not coming.
            [.., "[ignored]"] => None,
            [name, from, "->", to, ..] => Some(Pending {
                name: name.to_string(),
                from: from.to_string(),
                to: to.to_string(),
                manager: Manager::Pacman,
                release: None,
            }),
            _ => None,
        }
    };
    text.lines().filter_map(parse).collect()
}

/// `Inst name [old] (new suite [arch])`, as `apt-get -s upgrade` prints.
fn parse_apt(text: &str) -> Vec<Pending> {
    let parse = |line: &str| {
        let rest = line.strip_prefix("Inst ")?;
        let name = rest.split_whitespace().next()?;
        let from = rest.split_once('[').and_then(|(_, r)| r.split_once(']')).map(|(v, _)| v).unwrap_or("");
        let to = rest.split_once('(')?.1.split_whitespace().next()?;
        // A brand-new dependency has no old version in brackets before the parenthesis.
        let from = if rest.find('[') < rest.find('(') { from } else { "" };
        Some(Pending {
            name: name.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            manager: Manager::Apt,
            release: None,
        })
    };
    text.lines().filter_map(parse).collect()
}

/// `name.arch  version  repository`, as `dnf check-update` prints.
fn parse_dnf(text: &str) -> Vec<Pending> {
    let mut pending = Vec::new();
    for line in text.lines() {
        // What follows this heading is a list of replacements, not of updates.
        if line.starts_with("Obsoleting") {
            break;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if let [name, version, _repository] = fields.as_slice() {
            if let Some((name, _arch)) = name.rsplit_once('.') {
                let starts_with_digit = version.chars().next().is_some_and(|c| c.is_ascii_digit());
                if starts_with_digit {
                    pending.push(Pending {
                        name: name.to_string(),
                        from: String::new(),
                        to: version.to_string(),
                        manager: Manager::Dnf,
                        release: None,
                    });
                }
            }
        }
    }
    pending
}

/// What `zypper -x list-updates` prints: one `<update kind="package" name="…"
/// edition="new" edition-old="old" …>` for each. [Run against openSUSE Tumbleweed
/// 20261202 in a container.]
fn parse_zypper(text: &str) -> Vec<Pending> {
    let said = |tag: &str, key: &str| -> Option<String> {
        let rest = tag.split_once(&format!(" {key}=\""))?.1;
        Some(rest.split('"').next()?.replace("&amp;", "&"))
    };
    text.split("<update ")
        .skip(1)
        .filter_map(|rest| {
            // (With the space each attribute is looked for after.)
            let tag = format!(" {}", rest.split('>').next()?);
            let tag = tag.as_str();
            if said(tag, "kind").as_deref() != Some("package") {
                return None;
            }
            Some(Pending {
                name: said(tag, "name").filter(|name| !name.is_empty())?,
                from: said(tag, "edition-old").unwrap_or_default(),
                to: said(tag, "edition")?,
                manager: Manager::Zypper,
                release: None,
            })
        })
        .collect()
}

/// What `fwupdmgr get-updates --json` prints: each device with the releases newer than
/// what it has, newest first. [Run against fwupd's own test device, a pretend webcam.]
fn parse_fwupd(text: &str) -> Vec<Pending> {
    // (It may say a line or two before the JSON.)
    let Some(json) = text.find('{').map(|at| &text[at..]) else { return Vec::new() };
    let Ok(answer) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let devices = answer["Devices"].as_array().cloned().unwrap_or_default(); // (not shown)
    devices
        .iter()
        .filter_map(|device| {
            let newest = device["Releases"].as_array()?.first()?; // (not shown)
            Some(Pending {
                name: device["Name"].as_str().filter(|name| !name.trim().is_empty())?.trim().to_string(), // (not shown)
                from: device["Version"].as_str().unwrap_or_default().to_string(),
                to: newest["Version"].as_str()?.to_string(),
                manager: Manager::Firmware,
                release: None,
            })
        })
        .collect()
}

/// `application<TAB>version`, as `flatpak remote-ls --updates --columns=application,version` prints.
/// What `flatpak update` says it would do, read from the list it prints before asking
/// to go ahead: ` 1.\t\torg.example.App\tstable\tu\tflathub\t< 2 MB`. Only updates
/// (`u`) are counted; what would be installed alongside them is not something waiting.
fn parse_flatpak(text: &str) -> Vec<Pending> {
    let parse = |line: &str| {
        let fields: Vec<&str> = line.split('\t').map(str::trim).filter(|f| !f.is_empty()).collect();
        let numbered = fields.first()?.strip_suffix('.')?.chars().all(|c| c.is_ascii_digit());
        let name = *fields.get(1)?;
        let updating = fields.iter().skip(2).any(|f| *f == "u");
        (numbered && updating && name.contains('.') && !name.contains(' ')).then(|| Pending {
            name: name.to_string(),
            from: String::new(),
            to: String::new(),
            manager: Manager::Flatpak,
            release: None,
        })
    };
    text.lines().filter_map(parse).collect()
}

/// Asked without "yes to everything" and with nobody at a terminal, Flatpak lists what
/// an update would change and then answers its own question with "no". That list is
/// the truth about what is waiting. (`remote-ls --updates` is not: it also names apps
/// whose source merely describes them differently, such as the Fedora apps an Atomic
/// desktop comes with, which no update ever clears.) Once for this person's apps and
/// once for everyone's.
const FLATPAK_WAITING: [&[&str]; 2] = [&["update", "--user"], &["update", "--system"]];

/// What `rpm-ostree upgrade --check` says is available: one thing, the system itself.
fn parse_rpm_ostree(text: &str) -> Vec<Pending> {
    if !text.contains("AvailableUpdate") {
        return Vec::new();
    }
    let field = |name: &str| {
        text.lines()
            .skip_while(|line| !line.contains("AvailableUpdate"))
            .find_map(|line| line.trim().strip_prefix(name).map(|v| v.trim().to_string()))
    };
    // "41.20241112.0 (2024-11-12T01:02:03Z)": the version, without when it was built.
    let version = field("Version:").map(|v| v.split(" (").next().unwrap_or(&v).to_string()).unwrap_or_default();
    let what = field("Diff:").unwrap_or_default();
    vec![Pending {
        name: if what.is_empty() { "The system".to_string() } else { format!("The system ({what})") },
        from: String::new(),
        to: version,
        manager: Manager::RpmOstree,
        release: None,
    }]
}

/// Where Fedora lists what it has released, betas included and marked as such.
const FEDORA_RELEASES: &str = "https://fedoraproject.org/releases.json";

/// The newest finished release in Fedora's list for this flavour (all flavours when
/// `variant` is empty). "45 Beta" is not a number and so is not counted.
fn newest_fedora(list: &str, variant: &str) -> Option<u32> {
    let list: serde_json::Value = serde_json::from_str(list).ok()?;
    list.as_array()?
        .iter()
        .filter(|entry| {
            variant.is_empty() || entry["variant"].as_str().is_some_and(|v| v.eq_ignore_ascii_case(variant))
        })
        .filter_map(|entry| entry["version"].as_str()?.parse::<u32>().ok())
        .max()
}

/// Is there a whole new release of a Fedora image system, such as 45 for one on 44?
/// `rpm-ostree upgrade` never says so: it only follows the release already in use.
/// Only for systems that follow Fedora's own numbered images; one built by someone
/// else (which follows "stable" or "latest") moves on by itself.
fn newer_release(host: &dyn Host) -> Option<Pending> {
    if !host.has("curl") {
        return None;
    }
    let about = host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release"))?;
    if os_release_value(&about, "ID")? != "fedora" {
        return None;
    }
    let now: u32 = os_release_value(&about, "VERSION_ID")?.parse().ok()?;
    let status: serde_json::Value =
        serde_json::from_str(&host.run("rpm-ostree", &["status", "--json"]).ok()?.stdout).ok()?;
    let booted = status["deployments"].as_array()?.iter().find(|d| d["booted"].as_bool() == Some(true))?;
    let from = booted["container-image-reference"].as_str().or_else(|| booted["origin"].as_str())?;
    let variant = os_release_value(&about, "VARIANT_ID").unwrap_or_default();
    let list = host.run("curl", &["-fsSL", "--max-time", "20", FEDORA_RELEASES]).ok().filter(|out| out.code == 0)?;
    let newest = newest_fedora(&list.stdout, &variant).filter(|newest| *newest > now)?;
    // "fedora:fedora/44/x86_64/kinoite", or "…quay.io/fedora/fedora-kinoite:44".
    let target = if from.contains(&format!("/{now}/")) {
        let target = from.replacen(&format!("/{now}/"), &format!("/{newest}/"), 1);
        // The place it comes from can say whether it has that one yet.
        if let (true, Some((remote, branch))) = (host.has("ostree"), target.split_once(':')) {
            if let Ok(out) = host.run("ostree", &["remote", "refs", remote]) {
                if out.code == 0 && !out.stdout.lines().any(|line| line.trim() == target || line.trim() == branch) {
                    return None;
                }
            }
        }
        target
    } else {
        format!("{}:{newest}", from.strip_suffix(&format!(":{now}"))?)
    };
    let name = match os_release_value(&about, "VARIANT") {
        Some(flavour) if !flavour.is_empty() => format!("Fedora {flavour} {newest}"),
        _ => format!("Fedora Linux {newest}"),
    };
    Some(Pending {
        name,
        from: now.to_string(),
        to: newest.to_string(),
        manager: Manager::RpmOstree,
        release: Some(target),
    })
}

/// Ubuntu's own answer to whether a newer release is out for this one (it follows the
/// person's choice of long-term releases only, or every one): `do-release-upgrade -c`
/// says "New release '24.04.5 LTS' available." Moving to it is left to Ubuntu's own
/// upgrader, which asks its questions as it goes. [Run in an Ubuntu 22.04 container.]
fn newer_ubuntu(host: &dyn Host, report: &Report) -> Option<String> {
    if !report.managers.contains(&Manager::Apt) || !host.has("do-release-upgrade") {
        return None;
    }
    // Ubuntu itself: on what is built from it (Mint, Pop!_OS) the tool would speak of
    // Ubuntu's releases, and their own upgraders are the way.
    let about = host.read("/etc/os-release").or_else(|| host.read("/usr/lib/os-release"))?;
    if os_release_value(&about, "ID")? != "ubuntu" {
        return None;
    }
    // It asks Ubuntu's servers. Not long: the list of updates waits for this answer,
    // and on a network that answers nothing it must not wait minutes.
    let out = host.run_briefly("do-release-upgrade", &["-c"], 20).ok()?;
    let said = out.stdout.lines().find_map(|line| line.trim().strip_prefix("New release '"))?; // (not shown)
    let name = said.split('\'').next()?.trim();
    // (A name, not whatever else a line might hold.)
    let plain =
        !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || " .-".contains(c));
    plain.then(|| name.to_string())
}

/// Is a whole-image system in the middle of changing itself? Its updater works on
/// after the program that asked has gone, and says so when asked how things stand.
pub fn image_changing(host: &dyn Host) -> bool {
    if !host.has("rpm-ostree") || !host.exists("/run/ostree-booted") {
        return false;
    }
    let Ok(out) = host.run("rpm-ostree", &["status", "--json"]) else { return false };
    serde_json::from_str::<serde_json::Value>(&out.stdout)
        .is_ok_and(|status| status.get("transaction").is_some_and(|t| !t.is_null()))
}

/// Has a newer image been fetched that takes over at the next start? Then the first
/// of the system's images is not the one that is running.
fn image_staged(host: &dyn Host) -> bool {
    if !host.has("rpm-ostree") || !host.exists("/run/ostree-booted") {
        return false;
    }
    let Ok(out) = host.run("rpm-ostree", &["status", "--json"]) else { return false };
    serde_json::from_str::<serde_json::Value>(&out.stdout)
        .ok()
        .and_then(|status| status["deployments"].as_array().and_then(|all| all.first().cloned()))
        .is_some_and(|first| first["booted"].as_bool() == Some(false))
}

fn pending_for(host: &dyn Host, manager: Manager) -> Result<Vec<Pending>> {
    let failed = |tool: &str, out: &Output| {
        Error::Unsupported(format!("{tool} could not check for updates (it ended with code {}).", out.code))
    };
    match manager {
        Manager::Pacman if host.has("checkupdates") => {
            // 0: updates listed. 2: none. Anything else: it could not check.
            let out = host.run("checkupdates", &[])?;
            match out.code {
                0 | 2 => Ok(parse_pacman(&out.stdout)),
                _ => Err(failed("checkupdates", &out)),
            }
        }
        // Prints what is newer in the package lists already on disk; ends with 1 when
        // nothing is.
        Manager::Pacman => Ok(parse_pacman(&host.run("pacman", &["-Qu"])?.stdout)),
        Manager::Apt => {
            // As the install runs it (`--with-new-pkgs`): an update that brings a new
            // package along, as a new kernel does, is not held back and left unsaid.
            let out = host.run("apt-get", &["-s", "-o", "Debug::NoLocking=true", "--with-new-pkgs", "upgrade"])?;
            if out.code != 0 {
                return Err(failed("apt", &out));
            }
            Ok(parse_apt(&out.stdout))
        }
        Manager::Dnf => {
            // 100: updates listed. 0: none.
            let out = host.run("dnf", &["-q", "check-update"])?;
            match out.code {
                0 | 100 => Ok(parse_dnf(&out.stdout)),
                _ => Err(failed("dnf", &out)),
            }
        }
        Manager::Zypper => {
            // From the lists already on disk (refreshing them needs a password; the
            // system's own timer does it). As XML, which says both versions.
            let out = host.run("zypper", &["--non-interactive", "--no-refresh", "-x", "list-updates"])?;
            match out.code {
                0 => Ok(parse_zypper(&out.stdout)),
                _ => Err(failed("zypper", &out)),
            }
        }
        Manager::RpmOstree => {
            // A newer image already fetched and waiting for a restart is not waiting
            // to be installed again.
            // Nor is anything while it is busy installing: it would only answer that
            // it is busy.
            if image_staged(host) || image_changing(host) {
                return Ok(Vec::new());
            }
            // A whole new release takes the place of an update to this one: moving
            // to it brings everything up to date.
            if let Some(release) = newer_release(host) {
                return Ok(vec![release]);
            }
            // 0: a newer image is described. 77: there is none.
            let out = host.run("rpm-ostree", &["upgrade", "--check"])?;
            match out.code {
                0 => Ok(parse_rpm_ostree(&out.stdout)),
                77 => Ok(Vec::new()),
                _ if out.stdout.contains("No updates") || out.stdout.contains("No upgrade") => Ok(Vec::new()),
                _ => Err(failed("rpm-ostree", &out)),
            }
        }
        Manager::Firmware => {
            // From the list fwupd keeps itself (its own timer refreshes it). 0: updates
            // listed. 2: nothing to do. Never asks anything.
            let out = host.run("fwupdmgr", &["get-updates", "--json", "--no-unreported-check"])?;
            // (Anything else: fwupd cannot work here, in a container or with no
            // devices it knows. That is nothing waiting, not a check that failed.)
            match out.code {
                0 | 2 => Ok(parse_fwupd(&out.stdout)),
                _ => Ok(Vec::new()),
            }
        }
        Manager::Flatpak => {
            let mut pending: Vec<Pending> = Vec::new();
            let mut answered = false;
            let mut last = None;
            for args in FLATPAK_WAITING {
                let out = host.run("flatpak", args)?;
                let found = parse_flatpak(&out.stdout);
                // It ends with 0 when nothing is waiting and with 1 when it listed
                // what is and then declined its own question.
                if out.code == 0 || !found.is_empty() {
                    answered = true;
                    for found in found {
                        // The same app can be there for everyone and for this person.
                        if !pending.iter().any(|p| p.name == found.name) {
                            pending.push(found);
                        }
                    }
                } else {
                    last = Some(out);
                }
            }
            // One of the two not answering (no apps of that kind, say) is not a failure.
            match (answered, last) {
                (false, Some(out)) => Err(failed("Flatpak", &out)),
                _ => Ok(pending),
            }
        }
    }
}

/// Is the running kernel one that has since been replaced or removed?
fn restart_needed(host: &dyn Host) -> bool {
    // A whole-image system: a newer image is in place and waiting.
    if image_staged(host) {
        return true;
    }
    // Debian and Ubuntu leave a note; so does zypper.
    if host.exists("/var/run/reboot-required")
        || host.exists("/run/reboot-required")
        || host.exists("/run/reboot-needed")
    {
        return true;
    }
    // Firmware written but not yet in use: fwupd marks the device.
    if host.has("fwupdmgr") {
        let waits = host.run("fwupdmgr", &["get-devices", "--json", "--no-unreported-check"]).is_ok_and(|out| {
            out.code == 0 && (out.stdout.contains("\"needs-reboot\"") || out.stdout.contains("\"needs-shutdown\""))
        });
        if waits {
            return true;
        }
    }
    // Inside a container the kernel is the host's, and never has its files here.
    if host.exists("/run/.containerenv") || host.exists("/.dockerenv") {
        return false;
    }
    // Elsewhere: the running kernel's own files are gone once a newer one replaced it.
    match first_line(host.read("/proc/sys/kernel/osrelease")) {
        Some(kernel) => host.exists("/usr/lib/modules") && !host.exists(&format!("/usr/lib/modules/{kernel}")),
        None => false,
    }
}

/// Look for updates. Never asks for a password and never changes the system.
pub fn check(host: &dyn Host, report: &Report) -> Check {
    let mut check = Check::default();
    for manager in &report.managers {
        match pending_for(host, *manager) {
            Ok(found) => check.pending.extend(found),
            Err(e) => check.problems.push(e.to_string()),
        }
    }
    check.restart_needed = restart_needed(host);
    check.newer_release = newer_ubuntu(host, report);
    check.installing = report.managers.contains(&Manager::RpmOstree) && image_changing(host);
    check.lists_fetched = if report.managers.contains(&Manager::Apt) {
        host.modified("/var/lib/apt/periodic/update-success-stamp").or_else(|| host.modified("/var/lib/apt/lists"))
    } else if report.managers.contains(&Manager::Pacman) && !host.has("checkupdates") {
        host.modified("/var/lib/pacman/sync")
    } else {
        None
    };
    check
}

/// The commands that install everything waiting, in order. Those that change the system
/// run through `pkexec`, which shows the desktop's own password prompt.
/// [pacman's was run for real through the app on Arch: 106 packages, a new kernel
/// among them. zypper's "dist-upgrade" was run for real in a Tumbleweed container, with
/// one update waiting. apt's and dnf's have not been run on a real system.]
pub fn update_commands(report: &Report) -> Vec<(Manager, &'static str, Vec<&'static str>)> {
    // One command, so one password prompt. The text is fixed; nothing is spliced into it.
    const APT: &str = "apt-get update && DEBIAN_FRONTEND=noninteractive apt-get -y \
                       -o Dpkg::Options::=--force-confold --with-new-pkgs upgrade";
    let command = |manager: &Manager| match manager {
        Manager::Pacman => (*manager, "pkexec", vec!["pacman", "-Syu", "--noconfirm"]),
        Manager::Apt => (*manager, "pkexec", vec!["sh", "-c", APT]),
        Manager::Dnf => (*manager, "pkexec", vec!["dnf", "-y", "upgrade", "--refresh"]),
        // A rolling openSUSE is moved on as a whole ("dist-upgrade", as its makers say
        // to: a plain update can leave it half way between two snapshots); a Leap
        // release takes its updates.
        Manager::Zypper if report.rolling => {
            (*manager, "pkexec", vec!["zypper", "--non-interactive", "dist-upgrade", "--auto-agree-with-licenses"])
        }
        Manager::Zypper => {
            (*manager, "pkexec", vec!["zypper", "--non-interactive", "update", "--auto-agree-with-licenses"])
        }
        // It asks for a password itself where the system wants one, which for the
        // person who set the device up it usually does not.
        Manager::RpmOstree => (*manager, "rpm-ostree", vec!["upgrade"]),
        Manager::Flatpak => (*manager, "flatpak", vec!["update", "-y", "--noninteractive"]),
        // It asks for the password itself. A restart it needs is said afterwards, not
        // made: `--no-reboot-check` keeps it from asking on a terminal nobody sees.
        Manager::Firmware => (*manager, "fwupdmgr", vec!["update", "-y", "--no-reboot-check", "--no-unreported-check"]),
    };
    report.managers.iter().map(command).collect()
}

/// Is this running as the administrator? (By the process's own word on Linux.)
fn is_root(host: &dyn Host) -> bool {
    host.read("/proc/self/status").is_some_and(|status| {
        status
            .lines()
            .any(|line| line.strip_prefix("Uid:").is_some_and(|ids| ids.split_whitespace().nth(1) == Some("0")))
    })
}

const NO_PASSWORD_PROMPT: &str =
    "Updating the system needs a way to ask for your password (pkexec, from polkit), which is not installed.";

/// Install every waiting update. `line` receives what the tools print. Stops at the
/// first tool that fails.
pub fn update(host: &dyn Host, report: &Report, line: &mut dyn FnMut(&str)) -> Result<()> {
    update_waiting(host, report, &[], line)
}

/// The same, through only the tools that have something waiting in `pending`: with
/// nothing but Flatpak apps to update, nobody is asked for a password for the system's
/// packages. With nothing known to be waiting, every tool is run.
pub fn update_waiting(host: &dyn Host, report: &Report, pending: &[Pending], line: &mut dyn FnMut(&str)) -> Result<()> {
    if report.managers.is_empty() {
        return Err(Error::Unsupported("There is nothing here that Crumpet Store can update.".to_string()));
    }
    let wanted = |manager: &Manager| pending.is_empty() || pending.iter().any(|p| p.manager == *manager);
    // Already the administrator (a server's root shell, `sudo crumpet-fetch`): there is
    // nobody to ask, and the tools are run as they are.
    let root = is_root(host);
    for (manager, program, args) in update_commands(report).into_iter().filter(|(manager, _, _)| wanted(manager)) {
        let (program, args) = match (program, root) {
            ("pkexec", true) => (args[0], args[1..].to_vec()),
            _ => (program, args),
        };
        if program == "pkexec" && !host.has("pkexec") {
            return Err(Error::Unsupported(NO_PASSWORD_PROMPT.to_string()));
        }
        // A new release of a whole-image system is moved to, not upgraded within.
        let release = pending.iter().filter(|p| p.manager == manager).find_map(|p| p.release.as_deref());
        let args = match release {
            Some(target) => vec!["rebase", target],
            None => args,
        };
        line(&format!("Updating through {}…", manager.label()));
        run_updater(host, manager, program, &args, line)?;
    }
    Ok(())
}

/// Run one updater to its end, and put what went wrong in words.
fn run_updater(
    host: &dyn Host,
    manager: Manager,
    program: &str,
    args: &[&str],
    line: &mut dyn FnMut(&str),
) -> Result<()> {
    match host.stream(program, args, line)? {
        0 => Ok(()),
        // zypper's way of saying it is done and a restart is wanted (102), or that it
        // updated itself (103): not failures.
        102 | 103 if manager == Manager::Zypper => Ok(()),
        // pkexec's own codes: the prompt was closed, or permission was refused.
        126 | 127 if program == "pkexec" => {
            Err(Error::Unsupported("Nothing was changed: the password prompt was closed or refused.".to_string()))
        }
        code => Err(Error::Unsupported(format!(
            "{} stopped with an error (code {code}). The details show what it said.",
            manager.label()
        ))),
    }
}

/// The command that brings one waiting update in and nothing else, where the tool can
/// do that and leave the system sound. `None` where it cannot: pacman's packages are
/// built against each other as they stand that day, so one brought forward alone can
/// stop working (or stop others), and a system that is one image has no parts to
/// update. Those are updated with everything else.
///
/// [The apt and dnf commands have not been run on a real machine.]
pub fn update_one_command(pending: &Pending) -> Option<(&'static str, Vec<&str>)> {
    let name = pending.name.as_str();
    // The name goes to the tool as one word of its own; one that could be read as an
    // option, or is not a name at all, is not passed on.
    let plain = !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-._:".contains(c));
    if !plain || pending.release.is_some() {
        return None;
    }
    match pending.manager {
        Manager::Flatpak => Some(("flatpak", vec!["update", "-y", "--noninteractive", name])),
        Manager::Apt => Some((
            "pkexec",
            vec![
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "apt-get",
                "-y",
                "-o",
                "Dpkg::Options::=--force-confold",
                "install",
                "--only-upgrade",
                name,
            ],
        )),
        Manager::Dnf => Some(("pkexec", vec!["dnf", "-y", "upgrade", name])),
        // (zypper's too are only updated together: on a rolling openSUSE one package
        // moved alone can break what it shares libraries with.)
        Manager::Pacman | Manager::Zypper | Manager::RpmOstree | Manager::Firmware => None,
    }
}

/// Install one waiting update by itself. `line` receives what the tool prints.
pub fn update_one(host: &dyn Host, pending: &Pending, line: &mut dyn FnMut(&str)) -> Result<()> {
    let Some((program, args)) = update_one_command(pending) else {
        return Err(Error::Unsupported(format!(
            "{} updates everything together, not one package alone.",
            pending.manager.label()
        )));
    };
    if program == "pkexec" && !host.has("pkexec") {
        return Err(Error::Unsupported(NO_PASSWORD_PROMPT.to_string()));
    }
    line(&format!("Updating through {}…", pending.manager.label()));
    run_updater(host, pending.manager, program, &args, line)
}

/// How far an update has got, worked out from what the tools print as they go.
/// Counted in packages: `total` is how many were waiting when it began.
pub struct Progress {
    total: usize,
    /// Finished by the tools that have already run.
    before: usize,
    /// Finished by the tool running now.
    now: usize,
}

impl Progress {
    pub fn new(total: usize) -> Progress {
        Progress { total, before: 0, now: 0 }
    }

    /// Take one line of output; the answer is the share done so far, 0 to 1.
    pub fn line(&mut self, line: &str) -> f32 {
        let line = line.trim();
        // "(3/12) upgrading foo" (pacman), "[ 3/12] Upgrading foo" (dnf): the tool's
        // own count, taken as a share of what it had to do.
        let counted = || -> Option<(usize, usize)> {
            let inner = line.strip_prefix(['(', '['])?.split([')', ']']).next()?;
            let (done, of) = inner.split_once('/')?;
            Some((done.trim().parse().ok()?, of.trim().parse().ok()?))
        };
        let lower = line.to_ascii_lowercase();
        let placing =
            ["upgrading", "installing", "reinstalling", "downgrading"].iter().any(|word| lower.contains(word));
        if line.starts_with("Updating through ") {
            // The next tool begins (see `update`).
            self.before += self.now;
            self.now = 0;
        } else if let (Some((done, of)), true) = (counted(), placing) {
            // dnf counts steps, several to a package: as a share of what is left.
            let left = self.total.saturating_sub(self.before);
            self.now = if of > left && of > 0 { done * left / of } else { done };
        } else if let Some(percent) = percent_in(line) {
            // A tool that says how far through one thing it is (rpm-ostree fetching the
            // system's image): that share of the one it is on.
            return self.share_of(self.before + self.now, percent);
        } else if line.starts_with("Setting up ") {
            // apt, one line for each package put in place.
            self.now += 1;
        } else if ["Updating ", "Installing "].iter().any(|start| line.starts_with(start)) && line.contains('/') {
            // Flatpak says so as it starts on each one: those before it are done.
            self.now += 1;
            return self.share(self.before + self.now - 1);
        }
        self.share(self.before + self.now)
    }

    fn share_of(&self, done: usize, part: f32) -> f32 {
        match self.total {
            0 => 0.0,
            total => ((done as f32 + part) / total as f32).min(0.97),
        }
    }

    fn share(&self, done: usize) -> f32 {
        match self.total {
            0 => 0.0,
            // Never quite full while it is still working: the last one may take a while.
            total => (done as f32 / total as f32).min(0.97),
        }
    }
}

/// "Receiving objects: 45% (120/266)": the 45, as a share.
fn percent_in(line: &str) -> Option<f32> {
    let before = line.split('%').next().filter(|_| line.contains('%'))?;
    let digits: String =
        before.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    digits.parse::<f32>().ok().filter(|p| *p <= 100.0).map(|p| p / 100.0)
}

/// Fetch fresh package lists where a check relies on the ones on disk (apt). Asks for a
/// password. Other systems fetch what they need while checking, or must not refresh
/// without updating (pacman).
pub fn refresh_lists(host: &dyn Host, report: &Report, line: &mut dyn FnMut(&str)) -> Result<()> {
    if !report.managers.contains(&Manager::Apt) {
        return Ok(());
    }
    let ran = match is_root(host) {
        true => host.stream("apt-get", &["update"], line)?,
        false => host.stream("pkexec", &["apt-get", "update"], line)?,
    };
    match ran {
        0 => Ok(()),
        126 | 127 => Err(Error::Unsupported(
            "The password prompt was closed, so the list of updates was not refreshed.".to_string(),
        )),
        code => Err(Error::Unsupported(format!("apt could not refresh its lists (code {code})."))),
    }
}

/// A made-up machine for the demo and for previews of other devices: it has the shape of
/// `platform` and a few updates waiting, which "installing" clears. One of them is for
/// harbor, an app the demo catalog has as installed by the system's packages.
pub fn demo_host(platform: &Platform) -> FakeHost {
    use crate::platform::LinuxFamily;
    let mut host = FakeHost {
        install_lines: vec![
            "Fetching the newest packages…".to_string(),
            "Installing updates…".to_string(),
            "Done. (Nothing was changed: this is the demo.)".to_string(),
        ],
        ..FakeHost::default()
    };
    match platform.os {
        Os::Linux => {}
        Os::Windows => {
            return host
                .command("cmd /C ver", 0, "\nMicrosoft Windows [Version 10.0.26100.2314]\n")
                .var("PROCESSOR_IDENTIFIER", "Example Family 25 Model 80")
                .var("COMPUTERNAME", "DEMO-PC")
        }
        Os::MacOs => {
            return host
                .command("sw_vers -productVersion", 0, "15.1\n")
                .command("sw_vers -buildVersion", 0, "24B83\n")
                .command("sysctl -n machdep.cpu.brand_string", 0, "Example M-series\n")
                .command("sysctl -n hw.memsize", 0, "17179869184\n")
        }
        Os::Android | Os::Ios => return host,
    }
    let family = platform.linux.as_ref().map(|l| l.family);
    let (id, pretty, version) = match family {
        Some(LinuxFamily::Arch) => ("arch", platform.os_name.clone(), "BUILD_ID=rolling\n".to_string()),
        Some(LinuxFamily::Fedora) => (
            "fedora",
            platform.os_name.clone(),
            "VERSION=\"41 (Workstation Edition)\"\nSUPPORT_END=2025-12-15\n".to_string(),
        ),
        _ if platform.os_name.starts_with("Ubuntu") => {
            ("ubuntu", format!("{} LTS", platform.os_name), "VERSION=\"24.04.1 LTS (Noble Numbat)\"\n".to_string())
        }
        _ => ("debian", platform.os_name.clone(), "VERSION=\"12 (bookworm)\"\n".to_string()),
    };
    host = host
        .file("/etc/os-release", &format!("ID={id}\nPRETTY_NAME=\"{pretty}\"\n{version}"))
        .file("/proc/sys/kernel/osrelease", "6.11.5-demo\n")
        .file("/proc/sys/kernel/hostname", "demo-computer\n")
        .file("/proc/cpuinfo", &"processor\t: 0\nmodel name\t: Example Processor 5600\n\n".repeat(8))
        .file("/proc/meminfo", "MemTotal:       16303428 kB\n")
        .file("/usr/lib/modules", "")
        .file("/usr/lib/modules/6.11.5-demo", "")
        .command("df -Pk /", 0, "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/demo 488245288 265400000 222845288 55% /\n")
        .var("XDG_CURRENT_DESKTOP", "KDE")
        .var("XDG_SESSION_TYPE", "wayland")
        .program("pkexec");
    host = match family {
        Some(LinuxFamily::Arch) => host
            .program("pacman")
            .program("checkupdates")
            .command(
                "checkupdates",
                0,
                "linux 6.11.5.arch1-1 -> 6.11.6.arch1-1\nmesa 1:24.2.5-1 -> 1:24.2.6-1\nfirefox 131.0.3-1 -> 132.0-1\n\
                 systemd 256.7-1 -> 256.8-1\nopenssl 3.3.2-1 -> 3.4.0-1\nharbor 5.2.0-1 -> 5.3.1-1\n",
            )
            .then("checkupdates", 2, ""),
        Some(LinuxFamily::Fedora) => host
            .program("dnf")
            .command(
                "dnf -q check-update",
                100,
                "\nkernel.x86_64  6.11.6-300.fc41  updates\nmesa-dri-drivers.x86_64  24.2.6-1.fc41  updates\n\
                 firefox.x86_64  132.0-2.fc41  updates\nsystemd.x86_64  256.8-1.fc41  updates\nopenssl-libs.x86_64  1:3.2.2-9.fc41  updates\n",
            )
            .then("dnf -q check-update", 0, "")
            // And a firmware update, for a keyboard that is plugged in.
            .program("fwupdmgr")
            .command(
                "fwupdmgr get-updates --json --no-unreported-check",
                0,
                r#"{"Devices":[{"Name":"Example Keyboard K2","Version":"1.0.4","Releases":[{"Version":"1.1.0"}]}]}"#,
            )
            .then("fwupdmgr get-updates --json --no-unreported-check", 2, "")
            .command("fwupdmgr get-devices --json --no-unreported-check", 0, r#"{"Devices":[]}"#),
        Some(LinuxFamily::Debian) => host
            .program("apt-get")
            .command(
                "apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade",
                0,
                "Reading package lists...\nInst linux-image-generic [6.8.0-47.47] (6.8.0-48.48 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst libgl1-mesa-dri [24.0.9-0ubuntu0.1] (24.0.9-0ubuntu0.2 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst firefox [131.0.3] (132.0 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst systemd [255.4-1ubuntu8.4] (255.4-1ubuntu8.5 Ubuntu:24.04/noble-updates [amd64])\n\
                 Inst openssl [3.0.13-0ubuntu3.4] (3.0.13-0ubuntu3.5 Ubuntu:24.04/noble-security [amd64])\n\
                 Inst harbor [5.0.3+ds1-2ubuntu1] (5.3.1+ds1-1 Ubuntu:24.04/noble-updates [amd64])\n\
                 Conf openssl (3.0.13-0ubuntu3.5 Ubuntu:24.04/noble-security [amd64])\n",
            )
            .then("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "Reading package lists...\n"),
        _ => host,
    };
    if platform.linux.as_ref().is_some_and(|l| l.flatpak) {
        let user = command_line("flatpak", FLATPAK_WAITING[0]);
        let system = command_line("flatpak", FLATPAK_WAITING[1]);
        let waiting = "Looking for updates…\n\n 1.\t   \tio.quillpad.Quillpad\tstable\tu\tflathub\t< 2.1 MB\n\nProceed with these changes to the user installation? [Y/n]: n\n";
        host = host
            .program("flatpak")
            .command(&user, 1, waiting)
            .then(&user, 0, "Looking for updates…\n\nNothing to update.\n")
            .command(&system, 0, "Looking for updates…\n\nNothing to update.\n");
    }
    host
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ubuntu_says_when_a_newer_release_is_out() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        // As Ubuntu 22.04 answered in a container.
        let said = "Checking for a new Ubuntu release\nNew release '24.04.5 LTS' available.\nRun 'do-release-upgrade' to upgrade to it.\n";
        const UBUNTU: &str = "NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"22.04\"\n";
        let host = FakeHost::default()
            .file("/etc/os-release", UBUNTU)
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 0, said);
        let report = describe(&host, &platform);
        assert_eq!(check(&host, &report).newer_release.as_deref(), Some("24.04.5 LTS"));
        // On what is built from Ubuntu, its tool speaks of Ubuntu's releases: not said.
        let mint = FakeHost::default()
            .file("/etc/os-release", "NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n")
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 0, said);
        assert_eq!(check(&mint, &describe(&mint, &platform)).newer_release, None);
        // None out, the tool missing (Debian), or an answer that is not a name.
        let none = FakeHost::default()
            .file("/etc/os-release", UBUNTU)
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 1, "Checking for a new Ubuntu release\nNo new release found.\n");
        assert_eq!(check(&none, &describe(&none, &platform)).newer_release, None);
        let debian = FakeHost::default().program("apt-get").command(
            "apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade",
            0,
            "",
        );
        assert_eq!(check(&debian, &describe(&debian, &platform)).newer_release, None);
        let odd = FakeHost::default()
            .file("/etc/os-release", UBUNTU)
            .program("apt-get")
            .program("do-release-upgrade")
            .command("apt-get -s -o Debug::NoLocking=true --with-new-pkgs upgrade", 0, "")
            .command("do-release-upgrade -c", 0, "New release '<b>$(rm)</b>' available.");
        assert_eq!(check(&odd, &describe(&odd, &platform)).newer_release, None);
    }

    #[test]
    fn firmware_is_checked_and_updated_through_fwupd() {
        // As fwupd answered for its own test device, shortened.
        let listed = r#"Idle…
{"Devices": [{"Name": "Integrated Webcam™", "DeviceId": "08d460be0f1f9f128413f816022a6439e0078018", "Version": "1.2.2", "Flags": ["updatable", "supported", "can-verify"], "Releases": [{"Version": "1.2.4", "Urgency": "medium"}]}]}"#;
        let found = parse_fwupd(listed);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].from.as_str(), found[0].to.as_str(), found[0].manager),
            ("1.2.2", "1.2.4", Manager::Firmware)
        );
        assert!(found[0].name.contains("Webcam"));
        assert!(parse_fwupd("{\"Devices\": []}").is_empty() && parse_fwupd("No updates available").is_empty());

        let platform = Platform::preset("linux-x64-arch").unwrap();
        let host = FakeHost::default()
            .program("fwupdmgr")
            .command("fwupdmgr get-updates --json --no-unreported-check", 0, listed)
            .command(
                "fwupdmgr get-devices --json --no-unreported-check",
                0,
                r#"{"Devices":[{"Flags":["updatable","needs-reboot"]}]}"#,
            );
        let report = describe(&host, &platform);
        assert!(report.managers.contains(&Manager::Firmware));
        let checked = check(&host, &report);
        assert_eq!(checked.pending.len(), 1);
        assert!(checked.restart_needed, "firmware written and waiting for a restart");
        assert!(Manager::Firmware.asks_for_password(), "never with nobody there");
        let commands = update_commands(&report);
        let firmware = commands.iter().find(|(manager, _, _)| *manager == Manager::Firmware).unwrap();
        assert_eq!((firmware.1, &firmware.2[..2]), ("fwupdmgr", &["update", "-y"][..]));
        // Nothing to do is not a failure (fwupd ends with 2).
        let none =
            FakeHost::default().program("fwupdmgr").command("fwupdmgr get-updates --json --no-unreported-check", 2, "");
        assert!(check(&none, &describe(&none, &platform)).problems.is_empty());
    }

    #[test]
    fn opensuse_is_checked_and_updated_with_zypper_as_a_whole_where_it_rolls() {
        // As Tumbleweed 20261202 answered in a container.
        let listed = r#"<?xml version='1.0'?>
<stream>
<message type="info">Loading repository data...</message>
<update-status version="0.6">
<update-list>
<update kind="package" name="openSUSE-build-key" edition="1.0-69.1" arch="x86_64" edition-old="1.0-68.1"><summary>The public gpg keys</summary><description>Keys &amp; more.
On two lines.</description><license/><source url="http://download.opensuse.org/update/tumbleweed/" alias="repo-update"/></update>
<update kind="patch" name="openSUSE-2026-1" edition="1"><summary>x</summary></update>
</update-list>
</update-status>
</stream>"#;
        let found = parse_zypper(listed);
        assert_eq!(found.len(), 1, "packages, not patches");
        assert_eq!(
            (found[0].name.as_str(), found[0].from.as_str(), found[0].to.as_str()),
            ("openSUSE-build-key", "1.0-68.1", "1.0-69.1")
        );
        assert!(parse_zypper("<stream><update-status><update-list/></update-status></stream>").is_empty());

        // (An rpm system; which one, the machine's own files say.)
        let platform = Platform::preset("linux-x64-fedora").unwrap();
        let tumbleweed = FakeHost::default()
            .file(
                "/etc/os-release",
                "NAME=\"openSUSE Tumbleweed\"\nID=\"opensuse-tumbleweed\"\nVERSION_ID=\"20261202\"\n",
            )
            .program("zypper")
            .program("dnf")
            .program("pkexec")
            .command("zypper --non-interactive --no-refresh -x list-updates", 0, listed);
        let report = describe(&tumbleweed, &platform);
        assert_eq!(report.managers, [Manager::Zypper], "not dnf, though it is there");
        assert!(report.rolling);
        assert_eq!(check(&tumbleweed, &report).pending.len(), 1);
        let commands = update_commands(&report);
        assert_eq!(commands[0].2[..3], ["zypper", "--non-interactive", "dist-upgrade"]);
        // A Leap release takes its updates.
        let leap = FakeHost::default()
            .file("/etc/os-release", "NAME=\"openSUSE Leap\"\nID=\"opensuse-leap\"\nVERSION_ID=\"15.6\"\n")
            .program("zypper");
        let report = describe(&leap, &platform);
        assert!(!report.rolling);
        assert_eq!(update_commands(&report)[0].2[..3], ["zypper", "--non-interactive", "update"]);
        assert!(update_one_command(&found[0]).is_none(), "only all together");
        // zypper on a Fedora (it can be installed there) does not take dnf's place.
        let fedora = FakeHost::default()
            .file("/etc/os-release", "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=44\n")
            .program("zypper")
            .program("dnf");
        assert_eq!(describe(&fedora, &platform).managers, [Manager::Dnf]);
        // It ends with 102 when it is done and wants a restart: done, not failed.
        let done = FakeHost::default()
            .file("/etc/os-release", "ID=\"opensuse-leap\"\n")
            .file("/proc/self/status", "Name:\tbilby\nUid:\t0\t0\t0\t0\n")
            .program("zypper")
            .command("zypper --non-interactive update --auto-agree-with-licenses", 102, "");
        let report = describe(&done, &platform);
        assert!(update(&done, &report, &mut |_| {}).is_ok(), "run as it is by root, and 102 is success");
        // A system Crumpet Store cannot update is still said to be one, with fwupd installed.
        let unknown = FakeHost::default().program("fwupdmgr");
        assert!(describe(&unknown, &platform).note.contains("does not know how to update"));
    }

    /// A tool that does not answer is stopped, and the check says so; one that does is
    /// read as before.
    #[cfg(unix)]
    #[test]
    fn a_tool_that_never_answers_is_stopped() {
        let quick = run_within("sh", &["-c", "echo hello"], std::time::Duration::from_secs(10)).unwrap();
        assert_eq!((quick.code, quick.stdout.trim()), (0, "hello"));
        let started = std::time::Instant::now();
        let stuck = run_within("sleep", &["30"], std::time::Duration::from_millis(300));
        assert!(matches!(stuck, Err(Error::Unsupported(_))), "{stuck:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "it was not waited out");
    }

    fn platform(name: &str) -> Platform {
        Platform::preset(name).unwrap()
    }

    #[test]
    fn each_tool_s_list_of_updates_is_read() {
        let pacman = parse_pacman("linux 6.11.5-1 -> 6.11.6-1\nheld 1-1 -> 2-1 [ignored]\n:: noise\n");
        assert_eq!(pacman.len(), 1, "a package the user holds back is not coming");
        assert_eq!(
            (pacman[0].name.as_str(), pacman[0].from.as_str(), pacman[0].to.as_str()),
            ("linux", "6.11.5-1", "6.11.6-1")
        );

        let apt = parse_apt(
            "Reading package lists...\nInst openssl [3.0.13-3.4] (3.0.13-3.5 Ubuntu:24.04/noble-security [amd64])\n\
             Inst libnew1 (1.2-1 Ubuntu:24.04/noble [amd64])\nConf openssl (3.0.13-3.5 Ubuntu:24.04/noble-security [amd64])\n",
        );
        assert_eq!(apt.len(), 2, "only the Inst lines are updates");
        assert_eq!((apt[0].from.as_str(), apt[0].to.as_str()), ("3.0.13-3.4", "3.0.13-3.5"));
        assert_eq!((apt[1].name.as_str(), apt[1].from.as_str(), apt[1].to.as_str()), ("libnew1", "", "1.2-1"));

        let dnf = parse_dnf(
            "\nkernel.x86_64  6.11.6-300.fc41  updates\nLast metadata expiration check\n\
             Obsoleting Packages\nold.noarch  1.0-1  updates\n",
        );
        assert_eq!(dnf.len(), 1);
        assert_eq!((dnf[0].name.as_str(), dnf[0].to.as_str()), ("kernel", "6.11.6-300.fc41"));

        // What Flatpak prints before asking to go ahead: updates, and a runtime that
        // would be installed with them, which is not something waiting.
        let flatpak = parse_flatpak(
            "Looking for updates…\n\n\n 1.\t   \torg.example.App\tstable\tu\tflathub\t< 192.5 kB\n 2.\t   \torg.example.Platform\t24.08\ti\tflathub\t< 80 MB\n 3.\t   \torg.other.Thing\tstable\tu\tfedora\t< 1 MB\n\nProceed with these changes to the user installation? [Y/n]: n\n",
        );
        assert_eq!(flatpak.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["org.example.App", "org.other.Thing"]);
        assert!(parse_flatpak("Looking for updates…\n\nNothing to update.\n").is_empty());
    }

    #[test]
    fn how_far_an_update_has_got_is_read_from_what_the_tools_print() {
        let mut progress = Progress::new(6);
        assert_eq!(progress.line("Updating through pacman…"), 0.0);
        assert_eq!(progress.line(":: Synchronizing package databases..."), 0.0);
        assert_eq!(progress.line("(2/4) checking keys in keyring"), 0.0, "not a package being put in place");
        assert!((progress.line("(2/4) upgrading linux") - 2.0 / 6.0).abs() < 0.01);
        assert!((progress.line("(4/4) upgrading zlib") - 4.0 / 6.0).abs() < 0.01);
        assert!((progress.line("Updating through Flatpak…") - 4.0 / 6.0).abs() < 0.01);
        assert!((progress.line("Updating app/org.example.App/x86_64/stable") - 4.0 / 6.0).abs() < 0.01);
        assert!((progress.line("Updating runtime/org.example.Platform/x86_64/24.08") - 5.0 / 6.0).abs() < 0.01);
        // More happened than was counted on: it never claims to be past the end.
        for _ in 0..5 {
            assert!(progress.line("Installing runtime/org.example.Extra/x86_64/1") <= 1.0);
        }
        let mut apt = Progress::new(2);
        apt.line("Updating through apt…");
        assert_eq!(apt.line("Unpacking openssl (3.0.13) over (3.0.12) ..."), 0.0);
        assert_eq!(apt.line("Setting up openssl (3.0.13) ..."), 0.5);
        let mut dnf = Progress::new(4);
        dnf.line("Updating through dnf…");
        assert_eq!(dnf.line("[2/8] Upgrading kernel-0:6.11.6-300.fc41.x86_64"), 0.25, "of the steps dnf itself counts");
        assert_eq!(Progress::new(0).line("anything"), 0.0);
    }

    #[test]
    fn a_linux_computer_is_described_from_its_own_files() {
        let host = demo_host(&platform("linux-x64-debian"));
        let report = describe(&host, &platform("linux-x64-debian"));
        assert_eq!(report.name, "Ubuntu 24.04 LTS");
        assert_eq!(report.tagline, "Linux 6.11.5-demo  ·  x86_64");
        let fact = |name: &str| report.facts.iter().find(|f| f.name == name).map(|f| f.value.as_str());
        assert_eq!(fact("Version"), Some("24.04.1 LTS (Noble Numbat)"));
        assert_eq!(fact("Processor"), Some("8 × Example Processor 5600"));
        assert_eq!(fact("Memory"), Some("16 GB"));
        assert_eq!(fact("Storage"), Some("213 GB free of 466 GB"));
        assert_eq!(fact("Desktop"), Some("KDE (Wayland)"));
        assert_eq!(fact("Updates through"), Some("apt, Flatpak"));
        assert_eq!(report.managers, [Manager::Apt, Manager::Flatpak]);
        assert_eq!(report.handoff, None);

        // A rolling distribution says so instead of showing an empty version.
        let arch = describe(&demo_host(&platform("linux-x64-arch")), &platform("linux-x64-arch"));
        assert!(arch.facts.iter().any(|f| f.name == "Version" && f.value.starts_with("Rolling release")));
        let fedora = describe(&demo_host(&platform("linux-x64-fedora")), &platform("linux-x64-fedora"));
        assert!(fedora.facts.iter().any(|f| f.name == "Supported until" && f.value == "2025-12-15"));
    }

    #[test]
    fn updates_are_found_installed_and_then_gone() {
        // (The Fedora one also has a keyboard's firmware waiting, updated last.)
        for (preset, command, waiting) in [
            ("linux-x64-arch", "pkexec pacman -Syu --noconfirm", 7),
            ("linux-x64-fedora", "pkexec dnf -y upgrade --refresh", 7),
        ] {
            let host = demo_host(&platform(preset));
            let report = describe(&host, &platform(preset));
            let before = check(&host, &report);
            assert_eq!(before.pending.len(), waiting, "{preset}: its packages and one Flatpak app");
            let firmware = before.pending.iter().filter(|p| p.manager == Manager::Firmware).count();
            assert!(before.problems.is_empty() && !before.restart_needed);

            let mut said = Vec::new();
            update(&host, &report, &mut |line| said.push(line.to_string())).unwrap();
            let mut ran = vec![command, "flatpak update -y --noninteractive"];
            if firmware > 0 {
                ran.push("fwupdmgr update -y --no-reboot-check --no-unreported-check");
            }
            assert_eq!(*host.streamed.lock().unwrap(), ran);
            assert!(said.iter().any(|l| l.starts_with("Updating through")));
            assert_eq!(check(&host, &report).pending, [], "{preset}: nothing is waiting afterwards");
        }
    }

    #[test]
    fn one_update_is_installed_by_itself_where_the_tool_can_do_that_safely() {
        let waiting = |name: &str, manager| Pending {
            name: name.to_string(),
            from: "1".to_string(),
            to: "2".to_string(),
            manager,
            release: None,
        };
        let host = FakeHost::default().program("pkexec");
        let mut said = Vec::new();
        update_one(&host, &waiting("org.example.Paint", Manager::Flatpak), &mut |l| said.push(l.to_string())).unwrap();
        update_one(&host, &waiting("vlc", Manager::Apt), &mut |_| {}).unwrap();
        update_one(&host, &waiting("vlc", Manager::Dnf), &mut |_| {}).unwrap();
        assert_eq!(
            *host.streamed.lock().unwrap(),
            [
                "flatpak update -y --noninteractive org.example.Paint",
                "pkexec env DEBIAN_FRONTEND=noninteractive apt-get -y -o Dpkg::Options::=--force-confold install --only-upgrade vlc",
                "pkexec dnf -y upgrade vlc",
            ]
        );
        assert_eq!(said, ["Updating through Flatpak…"]);

        // pacman's packages move together, and an image has no parts: not one alone.
        let host = FakeHost::default().program("pkexec");
        for manager in [Manager::Pacman, Manager::RpmOstree] {
            assert_eq!(update_one_command(&waiting("vlc", manager)), None);
            assert!(update_one(&host, &waiting("vlc", manager), &mut |_| {}).is_err());
        }
        // Nor a name that the tool could read as something else.
        for name in ["--help", "a b", "", "x;y"] {
            assert_eq!(update_one_command(&waiting(name, Manager::Flatpak)), None, "{name:?}");
        }
        assert!(host.streamed.lock().unwrap().is_empty(), "nothing was run");

        // No way to ask for the password: said, and nothing run. A closed prompt likewise.
        let bare = FakeHost::default();
        let error = update_one(&bare, &waiting("vlc", Manager::Apt), &mut |_| {}).unwrap_err().to_string();
        assert!(error.contains("pkexec"), "{error}");
        let closed = FakeHost { install_code: 126, ..FakeHost::default() }.program("pkexec");
        let error = update_one(&closed, &waiting("vlc", Manager::Apt), &mut |_| {}).unwrap_err().to_string();
        assert!(error.contains("password prompt was closed"), "{error}");
    }

    #[test]
    fn only_the_tools_with_something_waiting_are_run() {
        let host = demo_host(&platform("linux-x64-arch"));
        let report = describe(&host, &platform("linux-x64-arch"));
        let flatpak_only: Vec<Pending> =
            check(&host, &report).pending.into_iter().filter(|p| p.manager == Manager::Flatpak).collect();
        assert_eq!(flatpak_only.len(), 1);
        update_waiting(&host, &report, &flatpak_only, &mut |_| {}).unwrap();
        assert_eq!(
            *host.streamed.lock().unwrap(),
            ["flatpak update -y --noninteractive"],
            "no password prompt for pacman"
        );
    }

    #[test]
    fn apt_refreshes_and_upgrades_behind_one_password_prompt() {
        let host = demo_host(&platform("linux-x64-debian"));
        let report = describe(&host, &platform("linux-x64-debian"));
        let commands = update_commands(&report);
        assert_eq!((commands[0].1, commands[0].2[0], commands[0].2[1]), ("pkexec", "sh", "-c"));
        assert!(commands[0].2[2].starts_with("apt-get update && ") && commands[0].2[2].contains("--force-confold"));
        refresh_lists(&host, &report, &mut |_| {}).unwrap();
        assert_eq!(*host.streamed.lock().unwrap(), ["pkexec apt-get update"]);
    }

    #[test]
    fn a_closed_password_prompt_and_a_failing_tool_are_told_apart() {
        let mut host = demo_host(&platform("linux-x64-arch"));
        let report = describe(&host, &platform("linux-x64-arch"));
        host.install_code = 126;
        let refused = update(&host, &report, &mut |_| {}).unwrap_err().to_string();
        assert!(refused.contains("Nothing was changed"), "{refused}");
        assert_eq!(host.streamed.lock().unwrap().len(), 1, "the next tool is not tried");
        host.install_code = 1;
        assert!(update(&host, &report, &mut |_| {}).unwrap_err().to_string().contains("pacman stopped with an error"));

        // Without a way to ask for a password nothing is attempted.
        host.programs.retain(|p| p != "pkexec");
        host.streamed.lock().unwrap().clear();
        assert!(update(&host, &report, &mut |_| {}).unwrap_err().to_string().contains("pkexec"));
        assert!(host.streamed.lock().unwrap().is_empty());
    }

    #[test]
    fn a_tool_that_cannot_check_is_reported_and_the_others_still_are() {
        let host = demo_host(&platform("linux-x64-arch")).command("checkupdates", 1, "");
        let report = describe(&host, &platform("linux-x64-arch"));
        let found = check(&host, &report);
        assert_eq!(found.pending.len(), 1, "Flatpak still answered");
        assert_eq!(found.problems.len(), 1);

        // Without checkupdates, pacman's own lists are used and their age is given.
        let mut host = demo_host(&platform("linux-x64-arch")).command("pacman -Qu", 1, "");
        host.programs.retain(|p| p != "checkupdates");
        host.modified.insert("/var/lib/pacman/sync".to_string(), 1_700_000_000);
        let found = check(&host, &report);
        assert_eq!((found.pending.len(), found.lists_fetched), (1, Some(1_700_000_000)));
    }

    #[test]
    fn a_replaced_kernel_or_the_system_s_own_note_means_a_restart() {
        let host = demo_host(&platform("linux-x64-arch"));
        let report = describe(&host, &platform("linux-x64-arch"));
        assert!(!check(&host, &report).restart_needed);
        let mut replaced = demo_host(&platform("linux-x64-arch"));
        replaced.files.remove("/usr/lib/modules/6.11.5-demo");
        assert!(check(&replaced, &report).restart_needed, "the running kernel's files are gone");
        let noted = demo_host(&platform("linux-x64-debian")).file("/var/run/reboot-required", "");
        assert!(check(&noted, &report).restart_needed);
    }

    #[test]
    fn image_based_systems_and_other_devices_are_left_to_their_own_updaters() {
        let host = demo_host(&platform("linux-x64-fedora")).file("/run/ostree-booted", "");
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert_eq!(
            report.managers,
            [Manager::Flatpak, Manager::Firmware],
            "dnf must not be used on an image-based system"
        );
        assert!(report.note.contains("whole image") && report.note.contains("own updater"));
    }

    #[test]
    fn a_whole_image_system_is_updated_with_its_own_tool_and_then_wants_a_restart() {
        let available = "2 metadata, 0 content objects fetched; 788 B transferred in 1 seconds; 0 bytes content written\nAvailableUpdate:\n        Version: 41.20241112.0 (2024-11-12T01:02:03Z)\n         Commit: 0123abcd\n   GPGSignature: Valid signature by 0123\n           Diff: 45 upgraded, 2 added\n";
        let running = r#"{"deployments":[{"booted":true,"version":"41.20241101.0"}]}"#;
        let staged = r#"{"deployments":[{"booted":false,"staged":true,"version":"41.20241112.0"},{"booted":true,"version":"41.20241101.0"}]}"#;
        let host = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree upgrade --check", 0, available)
            .command("rpm-ostree status --json", 0, running)
            .then("rpm-ostree status --json", 0, staged);
        let report = describe(&host, &platform("linux-x64-fedora"));
        assert_eq!(report.managers, [Manager::RpmOstree, Manager::Flatpak, Manager::Firmware], "and never dnf");
        assert!(report.note.contains("takes over"));
        let before = check(&host, &report);
        let system: Vec<&Pending> = before.pending.iter().filter(|p| p.manager == Manager::RpmOstree).collect();
        assert_eq!(system.len(), 1);
        assert_eq!(
            (system[0].name.as_str(), system[0].to.as_str()),
            ("The system (45 upgraded, 2 added)", "41.20241112.0")
        );
        assert!(!before.restart_needed);

        update_waiting(&host, &report, &before.pending, &mut |_| {}).unwrap();
        assert_eq!(host.streamed.lock().unwrap()[0], "rpm-ostree upgrade", "no password prompt of Crumpet Store's own");
        // The new image is in place: nothing is waiting but a restart.
        let after = check(&host, &report);
        assert!(after.pending.is_empty(), "{:?}", after.pending);
        assert!(after.restart_needed);

        // Nothing newer: its own way of saying so is not an error.
        let current = demo_host(&platform("linux-x64-fedora"))
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
            .command("rpm-ostree status --json", 0, running);
        let report = describe(&current, &platform("linux-x64-fedora"));
        let found = check(&current, &report);
        assert!(found.problems.is_empty() && found.pending.iter().all(|p| p.manager != Manager::RpmOstree));
        // How far the image has come is read from what the tool prints.
        let mut progress = Progress::new(1);
        progress.line("Updating through rpm-ostree…");
        assert_eq!(progress.line("Receiving objects: 45% (120/266) 1.2 MB/s 30 MB"), 0.45);

        let windows = describe(&demo_host(&platform("windows-x64")), &platform("windows-x64"));
        assert_eq!(windows.handoff.as_ref().map(|h| h.label), Some("Open Windows Update"));
        assert!(windows.facts.iter().any(|f| f.name == "Version" && f.value == "10.0.26100.2314"));
        assert!(windows.managers.is_empty());
        assert!(update(&demo_host(&platform("windows-x64")), &windows, &mut |_| {}).is_err());

        let mac = describe(&demo_host(&platform("macos-arm64")), &platform("macos-arm64"));
        assert_eq!(mac.name, "macOS 15.1");
        assert!(mac.facts.iter().any(|f| f.name == "Memory" && f.value == "16 GB"));
        let phone = describe(&demo_host(&platform("android-arm64")), &platform("android-arm64"));
        assert!(phone.handoff.is_none() && phone.note.contains("Settings"));
    }

    #[test]
    fn a_new_release_of_a_whole_image_system_is_offered_and_moved_to() {
        let about = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=44\nVARIANT=\"Kinoite\"\nVARIANT_ID=kinoite\n";
        let list = r#"[{"version":"44","variant":"Kinoite"},{"version":"45","variant":"Kinoite"},
            {"version":"46 Beta","variant":"Kinoite"},{"version":"47","variant":"Server"}]"#;
        let curl = format!("curl -fsSL --max-time 20 {FEDORA_RELEASES}");
        let machine = |status: &str| {
            demo_host(&platform("linux-x64-fedora"))
                .file("/run/ostree-booted", "")
                .file("/etc/os-release", about)
                .program("rpm-ostree")
                .program("curl")
                .program("ostree")
                .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
                .command("rpm-ostree status --json", 0, status)
                .command(&curl, 0, list)
        };
        let system = |host: &FakeHost| -> Vec<Pending> {
            let report = describe(host, &platform("linux-x64-fedora"));
            check(host, &report).pending.into_iter().filter(|p| p.manager == Manager::RpmOstree).collect()
        };

        // Nothing newer within 44, but 45 is out: that is what is waiting. Not the beta
        // of 46, and not a 47 that only another flavour has.
        let branch = r#"{"deployments":[{"booted":true,"origin":"fedora:fedora/44/x86_64/kinoite"}]}"#;
        let host = machine(branch).command("ostree remote refs fedora", 0, "fedora:fedora/45/x86_64/kinoite\n");
        let found = system(&host);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].from.as_str(), found[0].to.as_str()),
            ("Fedora Kinoite 45", "44", "45")
        );
        let report = describe(&host, &platform("linux-x64-fedora"));
        update_waiting(&host, &report, &found, &mut |_| {}).unwrap();
        assert_eq!(host.streamed.lock().unwrap()[0], "rpm-ostree rebase fedora:fedora/45/x86_64/kinoite");

        // Announced, but not yet where this system gets its images: not offered.
        assert!(system(&machine(branch).command("ostree remote refs fedora", 0, "fedora:fedora/44/x86_64/kinoite\n"))
            .is_empty());

        // A system that follows a container image moves to the next one's tag.
        let image = r#"{"deployments":[{"booted":true,"container-image-reference":"ostree-image-signed:docker://quay.io/fedora/fedora-kinoite:44"}]}"#;
        assert_eq!(
            system(&machine(image))[0].release.as_deref(),
            Some("ostree-image-signed:docker://quay.io/fedora/fedora-kinoite:45")
        );

        // Still being moved to (started before Crumpet Store was closed, say): it is being
        // installed, not waiting, and asking again is not offered.
        let busy = r#"{"transaction":["rebase","client","/run/x"],"deployments":[{"booted":true,"origin":"fedora:fedora/44/x86_64/kinoite"}]}"#;
        let host = machine(busy);
        let found = check(&host, &describe(&host, &platform("linux-x64-fedora")));
        assert!(found.installing && found.problems.is_empty());
        assert!(found.pending.iter().all(|p| p.manager != Manager::RpmOstree));
        let host = machine(branch);
        assert!(!check(&host, &describe(&host, &platform("linux-x64-fedora"))).installing);

        // One that follows somebody else's "stable" is left to them, and so is one
        // already on the newest.
        let other = r#"{"deployments":[{"booted":true,"container-image-reference":"ostree-image-signed:docker://ghcr.io/example/desk:stable"}]}"#;
        assert!(system(&machine(other)).is_empty());
        let newest = r#"{"deployments":[{"booted":true,"origin":"fedora:fedora/45/x86_64/kinoite"}]}"#;
        assert!(system(&machine(newest).file("/etc/os-release", &about.replace("=44", "=45"))).is_empty());
    }
}
