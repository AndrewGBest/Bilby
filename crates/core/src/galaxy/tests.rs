use super::*;
use crate::error::Error;
use sha2::{Digest, Sha256};

fn dirs(tag: &str) -> Dirs {
    let root = std::env::temp_dir().join(format!("bilby-galaxy-{tag}-{}", std::process::id()));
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

/// A server with one file, and what was asked of it.
struct Serves {
    file: Vec<u8>,
    asked: std::sync::Mutex<Vec<(String, String)>>,
}
impl Serves {
    fn new(file: &[u8]) -> Serves {
        Serves { file: file.to_vec(), asked: Default::default() }
    }
}
impl Http for Serves {
    fn get(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.asked.lock().unwrap().push((url.to_string(), authorization.to_string()));
        Ok(String::from_utf8(self.file.clone()).unwrap())
    }
    fn download(&self, _: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        std::fs::write(dest, &self.file)?;
        Ok(crate::http::hex(&Sha256::digest(&self.file)))
    }
}

#[test]
fn comet_is_fetched_from_its_makers_and_kept_only_when_it_is_the_pinned_file() {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let (url, sha256) = release().unwrap();
        assert_eq!(url, "https://github.com/imLinguin/comet/releases/download/v0.4.1/comet-x86_64-unknown-linux-gnu");
        assert_eq!(sha256.len(), 64);
    }
    if !cfg!(target_os = "linux") {
        assert!(release().is_none(), "only where the store starts GOG games itself");
    }
    let dirs = dirs("fetch");
    let http = Serves::new(b"#!/bin/sh\n");
    let sum = crate::http::hex(&Sha256::digest(b"#!/bin/sh\n"));
    let wrong = fetch_from(&http, &dirs, "https://example.invalid/comet", &"0".repeat(64), &mut |_, _| true);
    assert!(matches!(wrong, Err(Error::DigestMismatch { .. })));
    assert!(find(&dirs).is_none(), "a file that is not the pinned one is not kept");
    // An older version is removed when the new one is in place.
    std::fs::write(home(&dirs).join("comet-0.0.1"), b"old").unwrap();
    let comet = fetch_from(&http, &dirs, "https://example.invalid/comet", &sum, &mut |_, _| true).unwrap();
    assert_eq!(find(&dirs), Some(comet.clone()));
    let left: Vec<_> = std::fs::read_dir(home(&dirs)).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, [format!("comet-{COMET_VERSION}").as_str()]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&comet).unwrap().permissions().mode() & 0o777, 0o755);
    }
}

#[test]
fn the_name_a_game_shows_is_the_one_gog_has_for_the_account() {
    let http = Serves::new(br#"{"username":"Tyrian_Pilot","galaxyUserId":"5"}"#);
    assert_eq!(name(&http, "WORKING").unwrap(), "Tyrian_Pilot");
    assert_eq!(http.asked.lock().unwrap()[0], (USER_DATA.to_string(), "Bearer WORKING".to_string()));
    for odd in [r#"{"username":"two words"}"#, r#"{"username":"--quit"}"#, r#"{"username":""}"#, "{}", "<html>"] {
        assert!(name(&Serves::new(odd.as_bytes()), "WORKING").is_err(), "{odd}");
    }
}

#[test]
fn the_keys_are_kept_as_heroic_keeps_them() {
    let account = Account { access: "A".into(), lasting: "L".into(), user: "42".into(), name: "n".into() };
    let said: serde_json::Value = serde_json::from_str(&as_heroic_keeps(&account)).unwrap();
    let galaxy = &said["46899977096215655"];
    assert_eq!((galaxy["access_token"].as_str(), galaxy["refresh_token"].as_str()), (Some("A"), Some("L")));
    assert_eq!(galaxy["user_id"].as_str(), Some("42"), "Comet takes the number as a text");
}

/// A stand-in for Comet: it reads Heroic's file where Comet would, writes what it
/// read and what it was told beside it, and waits to be stopped.
#[cfg(target_os = "linux")]
fn pretend_comet(dir: &Path, reads: bool) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).unwrap();
    let program = dir.join("comet");
    let out = dir.join("told");
    let body = if reads {
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" \"$XDG_DATA_HOME\" \"$COMET_LOG\" > '{out}.args'\ncat \"$XDG_CONFIG_PATH/heroic/gog_store/auth.json\" > '{out}.keys'\nexec sleep 30\n",
            out = out.display()
        )
    } else {
        "#!/bin/sh\nexit 3\n".to_string()
    };
    std::fs::write(&program, body).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

#[cfg(target_os = "linux")]
#[test]
fn comet_is_handed_the_keys_through_a_pipe_and_nothing_is_left_behind() {
    let dirs = dirs("start");
    let program = pretend_comet(&dirs.cache.join("bin"), true);
    let private = dirs.cache.join("runtime");
    std::fs::create_dir_all(&private).unwrap();
    let data = home(&dirs).join("data");
    let account =
        Account { access: "WORK".into(), lasting: "LAST".into(), user: "48".into(), name: "Tyrian_Pilot".into() };
    let running = start(&program, &account, &data, &private).unwrap();
    let told = dirs.cache.join("bin").join("told");
    // What the stand-in wrote, once it has: it may still be writing as `start` returns.
    let read = |what: &str| {
        let began = std::time::Instant::now();
        loop {
            let text = std::fs::read_to_string(told.with_extension(what)).unwrap_or_default();
            if text.ends_with('\n') || text.ends_with('}') || began.elapsed() > std::time::Duration::from_secs(10) {
                return text;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    let keys: serde_json::Value = serde_json::from_str(&read("keys")).unwrap();
    assert_eq!(keys["46899977096215655"]["refresh_token"].as_str(), Some("LAST"));
    let args = read("args");
    assert_eq!(args, format!("--from-heroic --username Tyrian_Pilot --quit\n{}\noff\n", data.display()));
    assert!(!args.contains("WORK") && !args.contains("LAST"), "never on its command line");
    assert_eq!(std::fs::read_dir(&private).unwrap().count(), 0, "the pipe and its folder are gone once read");
    assert!(running.alive());
    // Dropped (as when the store itself ends): it ends.
    let still = running.alive.clone();
    drop(running);
    let began = std::time::Instant::now();
    while still.load(std::sync::atomic::Ordering::SeqCst) && began.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!still.load(std::sync::atomic::Ordering::SeqCst), "Comet stopped");
}

/// A stand-in for Comet that, asked to end as Ctrl+C asks, does `on_interrupt` (a
/// line of shell), and otherwise waits. It says it is ready, in a file beside it,
/// once it has read its keys with that in place.
#[cfg(target_os = "linux")]
fn comet_that(dir: &Path, on_interrupt: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).unwrap();
    let program = dir.join("comet");
    let body = format!(
        "#!/bin/sh\ncd '{dir}'\ntrap '{on_interrupt}' INT\ncat \"$XDG_CONFIG_PATH/heroic/gog_store/auth.json\" > /dev/null\ntouch ready\nwhile :; do sleep 0.1; done\n",
        dir = dir.display()
    );
    std::fs::write(&program, body).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

/// Comet started with a stand-in that does `on_interrupt`, once it is ready; and
/// where it writes what it says.
#[cfg(target_os = "linux")]
fn comet_doing(tag: &str, on_interrupt: &str) -> (Running, PathBuf) {
    let dirs = dirs(tag);
    let bin = dirs.cache.join("bin");
    let program = comet_that(&bin, on_interrupt);
    let private = dirs.cache.join("runtime");
    std::fs::create_dir_all(&private).unwrap();
    let account = Account { access: "W".into(), lasting: "L".into(), user: "48".into(), name: "n".into() };
    let running = start(&program, &account, &home(&dirs).join("data"), &private).unwrap();
    let began = std::time::Instant::now();
    while !bin.join("ready").exists() && began.elapsed() < std::time::Duration::from_secs(10) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(bin.join("ready").exists(), "the stand-in started");
    (running, bin.join("said"))
}

/// How long until `alive` says it has ended, looked at for up to ten seconds.
#[cfg(target_os = "linux")]
fn ended(alive: &std::sync::atomic::AtomicBool) -> Option<std::time::Duration> {
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(10) {
        if !alive.load(std::sync::atomic::Ordering::SeqCst) {
            return Some(began.elapsed());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    None
}

#[cfg(target_os = "linux")]
#[test]
fn comet_whose_last_game_has_gone_is_asked_to_end_and_given_time_to_send_first() {
    // As Comet does when asked to end: it sends what the games recorded (here, a
    // second and a half), then ends.
    let (running, said) = comet_doing("finish", "sleep 1.5; echo sent > said; exit 0");
    running.finish(std::time::Duration::from_secs(20));
    let took = ended(&running.alive).expect("it ended");
    assert_eq!(std::fs::read_to_string(&said).unwrap_or_default(), "sent\n", "and was not cut off");
    assert!(took >= std::time::Duration::from_secs(1), "{took:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_comet_that_does_not_end_when_its_last_game_has_gone_is_ended_in_the_end() {
    let (running, _) = comet_doing("stays", "");
    running.finish(std::time::Duration::from_millis(500));
    let took = ended(&running.alive).expect("ended");
    assert!(took >= std::time::Duration::from_millis(400), "only once its time was up: {took:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn comet_stopped_now_is_asked_to_end_and_made_to_if_it_does_not() {
    let (running, said) = comet_doing("now", "echo sent > said; exit 0");
    running.stop_and_wait();
    assert_eq!(std::fs::read_to_string(&said).unwrap_or_default(), "sent\n", "asked first");
    // One that does not end when asked is ended all the same, three seconds on.
    let (running, _) = comet_doing("deaf", "");
    let alive = running.alive.clone();
    running.stop();
    let took = ended(&alive).expect("ended");
    assert!(took >= ENDING - std::time::Duration::from_millis(300), "only once it had its chance: {took:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_comet_that_ends_at_once_is_said_to_have_not_started_and_leaves_nothing() {
    let dirs = dirs("ends");
    let program = pretend_comet(&dirs.cache.join("bin"), false);
    let private = dirs.cache.join("runtime");
    std::fs::create_dir_all(&private).unwrap();
    let account = Account { access: "W".into(), lasting: "L".into(), user: "48".into(), name: "n".into() };
    let began = std::time::Instant::now();
    assert!(start(&program, &account, &home(&dirs).join("data"), &private).is_err());
    assert!(began.elapsed() < std::time::Duration::from_secs(5), "not the whole ten seconds");
    assert_eq!(std::fs::read_dir(&private).unwrap().count(), 0);
    // Nor is anything passed for an account that is not one.
    let odd = Account { access: "W".into(), lasting: "L".into(), user: "1/2".into(), name: "n".into() };
    assert!(start(&program, &odd, &home(&dirs).join("data"), &private).is_err());
}

/// The release's zip as far as a test needs it: the service, and something else.
fn service_zip() -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let plain = zip::write::SimpleFileOptions::default();
    zip.start_file("GalaxyCommunication.exe", plain).unwrap();
    zip.write_all(b"MZ service").unwrap();
    zip.start_file("install-dummy-service.bat", plain).unwrap();
    zip.write_all(b"sc create ...").unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn only_the_service_is_kept_from_the_zip_it_comes_in() {
    let dirs = dirs("service");
    let parcel = service_zip();
    let sum = crate::http::hex(&Sha256::digest(&parcel));
    let http = Serves::new(&parcel);
    let wrong = fetch_service_from(&http, &dirs, "https://example.invalid/s.zip", &"0".repeat(64), &mut |_, _| true);
    assert!(matches!(wrong, Err(Error::DigestMismatch { .. })));
    assert!(find_service(&dirs).is_none());
    let service = fetch_service_from(&http, &dirs, "https://example.invalid/s.zip", &sum, &mut |_, _| true).unwrap();
    assert_eq!(find_service(&dirs), Some(service.clone()));
    assert_eq!(std::fs::read(&service).unwrap(), b"MZ service");
    let left: Vec<_> = std::fs::read_dir(home(&dirs)).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, [format!("service-{COMET_VERSION}.exe").as_str()], "nothing else from the zip, nor the zip");
}

#[cfg(unix)]
#[test]
fn galaxy_s_service_is_put_where_galaxy_keeps_it_and_registered_once() {
    use std::os::unix::fs::PermissionsExt;
    let dirs = dirs("register");
    let prefix = dirs.applications.join("Windows").join("game").join("prefix");
    std::fs::create_dir_all(&prefix).unwrap();
    // A stand-in for the launcher: it writes down what it was asked, and registers
    // the service as Windows would, in the registry Wine keeps as a file.
    let runner = dirs.cache.join("umu-run");
    std::fs::create_dir_all(&dirs.cache).unwrap();
    std::fs::write(
        &runner,
        "#!/bin/sh\nprintf '%s\\n' \"GAMEID=$GAMEID $*\" >> \"$WINEPREFIX/../asked\"\nprintf '[System\\\\\\\\ControlSet001\\\\\\\\Services\\\\\\\\GalaxyCommunication] 1\\n' >> \"$WINEPREFIX/system.reg\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&runner, std::fs::Permissions::from_mode(0o755)).unwrap();
    let service = dirs.cache.join("service.exe");
    std::fs::write(&service, b"MZ service").unwrap();
    // As the game's own launcher is run: with what is kept beside it.
    std::fs::write(prefix.join("../game"), "export GAMEID='umu-1135892318'\nexport STORE='gog'\n").unwrap();
    assert!(!has_service(&prefix));
    assert!(put_service(&runner, &prefix, &service).unwrap(), "registered now");
    assert!(has_service(&prefix));
    let put = prefix.join("drive_c/ProgramData/GOG.com/Galaxy/redists/GalaxyCommunication.exe");
    assert_eq!(std::fs::read(&put).unwrap(), b"MZ service");
    let asked = std::fs::read_to_string(prefix.join("../asked")).unwrap();
    assert_eq!(
        asked,
        "GAMEID=umu-1135892318 sc create GalaxyCommunication binpath=C:\\ProgramData\\GOG.com\\Galaxy\\redists\\GalaxyCommunication.exe\n"
    );
    // Once: a Windows that has it is left as it is, its file put back if it went.
    std::fs::remove_file(&put).unwrap();
    assert!(!put_service(&runner, &prefix, &service).unwrap());
    assert_eq!(std::fs::read_to_string(prefix.join("../asked")).unwrap(), asked);
    assert!(put.is_file());
}
