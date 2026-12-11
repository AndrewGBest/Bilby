//! Keeping the device on while something is being installed.
//!
//! An update of the system cut off half way can leave a computer that does not
//! start. The store already refuses to close while it works; this is for everything
//! else that would cut it off: the system's own "Shut down" and "Restart", going to
//! sleep after a while with nobody pressing anything, a laptop's lid being closed.
//! For as long as something is being installed the system is asked to hold off, and
//! says so itself to whoever asks it to shut down ("Crumpet Store is installing
//! updates").

use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// Ask the system to stay on (`true`), or let it go again (`false`). The real one
/// asks the system; a demo or a test asks nothing, or records what was asked.
pub type Awake = std::sync::Arc<dyn Fn(bool) + Send + Sync>;

/// The system's own way of being asked, where it has one this was written for.
///
/// Linux: `systemd-inhibit`, holding off shutdown, sleep and the lid for as long as
/// the program it runs lives. That program is `cat`, reading from a pipe whose other
/// end the store holds: letting go is closing the pipe, and so is the store dying,
/// however it dies, so the device is never held on by a store that is gone.
/// [Run on KDE Plasma: listed by `systemd-inhibit --list` while held and gone after.
/// That a shutdown asked for from the menu waits was not tried: it would have taken
/// the machine down had it not.]
///
/// macOS: `caffeinate`, until this program ends. [Written from its manual; not run.]
///
/// [Windows has its own calls for this (`ShutdownBlockReasonCreate`,
/// `SetThreadExecutionState`); they are not made yet. The store does not update
/// Windows itself, so what could be cut off there is one app's installer.]
pub fn real() -> Awake {
    let held: Mutex<Option<Child>> = Mutex::new(None);
    std::sync::Arc::new(move |on: bool| {
        let mut held = held.lock().unwrap();
        // Let go: the pipe closes with the child's handle, and it is not left behind.
        if let Some(mut child) = held.take() {
            drop(child.stdin.take());
            let _ = child.kill();
            let _ = child.wait();
        }
        if on {
            *held = hold();
        }
    })
}

fn hold() -> Option<Child> {
    let mut command = if cfg!(target_os = "linux") {
        let mut command = Command::new("systemd-inhibit");
        command.args([
            "--what=shutdown:sleep:idle:handle-lid-switch",
            "--who=Crumpet Store",
            "--why=Installing updates",
            "--mode=block",
            "cat",
        ]);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("caffeinate");
        command.args(["-ims", "-w", &std::process::id().to_string()]);
        command
    } else {
        return None;
    };
    // Not there (a system without systemd): nothing holds the device on, as before.
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
}

#[cfg(test)]
mod tests {
    /// Held, the system lists it; let go, it does not. Only where there is a systemd
    /// to ask and it lets this session hold anything (not in a container).
    #[cfg(target_os = "linux")]
    #[test]
    fn the_system_is_asked_to_stay_on_and_let_go_again() {
        let listed = || {
            std::process::Command::new("systemd-inhibit")
                .args(["--list", "--no-pager"])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| String::from_utf8_lossy(&out.stdout).contains("Installing updates"))
        };
        if listed().is_none() {
            return;
        }
        let awake = super::real();
        awake(true);
        // (It takes a moment to register.)
        let held = (0..40).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            listed() == Some(true)
        });
        awake(false);
        let let_go = (0..40).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            listed() == Some(false)
        });
        // A session that may not hold the system on never listed it: nothing to tell.
        if held {
            assert!(let_go, "held on after it was let go");
        }
    }
}
