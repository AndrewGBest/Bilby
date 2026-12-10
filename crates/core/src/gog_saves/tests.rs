use super::*;
use std::sync::Mutex;

/// GOG as these tests need it: a game's build and settings, its key, and a cloud
/// that keeps files packed as GOG does. Notes every request.
#[derive(Default)]
struct Gog {
    /// Each file as it is unpacked, by name, with the checksum it is kept under.
    files: Mutex<BTreeMap<String, (Vec<u8>, String)>>,
    asked: Mutex<Vec<String>>,
    settings: Mutex<String>,
    /// Refuse every write after this many: a sync cut short.
    fail_after: Mutex<Option<usize>>,
}

impl Gog {
    fn holding(files: &[(&str, &[u8])]) -> Gog {
        let gog = Gog::default();
        for (name, bytes) in files {
            gog.files.lock().unwrap().insert(name.to_string(), (bytes.to_vec(), pack(bytes).1));
        }
        gog
    }
    fn writes(&self) -> Vec<String> {
        self.asked.lock().unwrap().iter().filter(|asked| asked.starts_with("PUT")).cloned().collect()
    }
}

const BASE: &str = "https://cloudstorage.gog.com/v1/48628349957132247/53185703456489012";

impl Http for Gog {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(format!("GET {url}"));
        if url == "https://content-system.gog.com/products/7/os/windows/builds?generation=2" {
            return Ok(r#"{"items":[{"link":"https://cdn.gog.com/content-system/v2/meta/ab/cd/abcd"}]}"#.into());
        }
        if url == "https://content-system.gog.com/products/8/os/windows/builds?generation=2" {
            return Ok(r#"{"items":[{"link":"https://example.org/meta"}]}"#.into());
        }
        if url.starts_with("https://remote-config.gog.com/components/galaxy_client/clients/53185703456489012?") {
            return Ok(self.settings.lock().unwrap().clone());
        }
        Err(Error::NotFound(url.into()))
    }
    fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        use std::io::Write;
        self.asked.lock().unwrap().push(format!("DOWNLOAD {url}"));
        let meta = br#"{"clientId":"53185703456489012","clientSecret":"0123456789abcdef","baseProductId":"7"}"#;
        let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        packer.write_all(meta).unwrap();
        std::fs::write(dest, packer.finish().unwrap())?;
        Ok(String::new())
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push("GET token".into());
        if url.contains("client_id=53185703456489012&client_secret=0123456789abcdef")
            && url.contains("refresh_token=LASTING")
            && url.contains("without_new_session=1")
        {
            return Ok(r#"{"access_token":"GAME-KEY","user_id":"48628349957132247","expires_in":3600}"#.into());
        }
        Err(Error::Status { code: 400, url: url.into() })
    }
    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.asked.lock().unwrap().push(format!("LIST {url}"));
        assert_eq!(authorization, "Bearer GAME-KEY");
        assert_eq!(url, BASE);
        let files = self.files.lock().unwrap();
        if files.is_empty() {
            return Err(Error::Status { code: 404, url: url.into() });
        }
        let mut entries: Vec<serde_json::Value> = files
            .iter()
            .map(|(name, (_, hash))| serde_json::json!({ "name": name, "hash": hash, "last_modified": "2026-12-06T10:00:00+00:00" }))
            .collect();
        // GOG's own marks, and names that would lead elsewhere: never taken.
        entries.push(serde_json::json!({ "name": "saves/.marker", "hash": NOT_A_SAVE }));
        entries.push(serde_json::json!({ "name": "saves/../../escape", "hash": "x" }));
        entries.push(serde_json::json!({ "name": "/etc/passwd", "hash": "x" }));
        Ok(serde_json::Value::Array(entries).to_string())
    }
    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        _most: u64,
    ) -> Result<crate::http::Fetched> {
        self.asked.lock().unwrap().push(format!("FETCH {url}"));
        assert_eq!(authorization, "Bearer GAME-KEY");
        let name = url.strip_prefix(&format!("{BASE}/")).unwrap().replace("%20", " ");
        let files = self.files.lock().unwrap();
        let (bytes, _) = files.get(&name).ok_or_else(|| Error::Status { code: 404, url: url.into() })?;
        assert_eq!(wanted, ["x-object-meta-locallastmodified"]);
        Ok((bytes.clone(), vec![("x-object-meta-locallastmodified".into(), "2026-12-06T10:00:00Z".into())]))
    }
    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        if self.fail_after.lock().unwrap().is_some_and(|after| self.writes().len() >= after) {
            return Err(Error::Network("cut short".into()));
        }
        self.asked.lock().unwrap().push(format!("PUT {url}"));
        assert_eq!(authorization, "Bearer GAME-KEY");
        let said = |name: &str| headers.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string());
        // Packed, and said to be, with the checksum of what was sent.
        assert_eq!(said("Content-Encoding").as_deref(), Some("gzip"));
        assert_eq!(said("Etag"), Some(md5_hex(body)));
        let mut unpacked = Vec::new();
        use std::io::Read;
        flate2::read::GzDecoder::new(body).read_to_end(&mut unpacked).unwrap();
        let name = url.strip_prefix(&format!("{BASE}/")).unwrap().replace("%20", " ");
        self.files.lock().unwrap().insert(name, (unpacked, md5_hex(body)));
        Ok(())
    }
}

fn folder(tag: &str) -> PathBuf {
    let at = std::env::temp_dir().join(format!("bilby-gog-saves-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&at);
    std::fs::create_dir_all(&at).unwrap();
    at
}

fn cloud() -> Cloud {
    Cloud {
        access: "GAME-KEY".into(),
        user: "48628349957132247".into(),
        client: Client { id: "53185703456489012".into(), secret: "0123456789abcdef".into() },
    }
}

#[test]
fn which_games_have_cloud_saves_and_where_gog_says() {
    let scratch = folder("client");
    let gog = Gog::default();
    let client = client_of(&gog, &scratch, 7).unwrap().unwrap();
    assert_eq!(client, Client { id: "53185703456489012".into(), secret: "0123456789abcdef".into() });
    assert!(std::fs::read_dir(&scratch).unwrap().next().is_none(), "the packed description is not left behind");
    // A game with no build for Windows, and a description from somewhere else.
    assert_eq!(client_of(&gog, &scratch, 9).unwrap(), None);
    assert!(client_of(&gog, &scratch, 8).is_err());
    // Its settings: off, on with places, on with none (Galaxy's own place).
    *gog.settings.lock().unwrap() = r#"{"content":{"Windows":{"cloudStorage":{"enabled":false}}}}"#.into();
    assert_eq!(locations(&gog, &client).unwrap(), None);
    *gog.settings.lock().unwrap() = r#"{"content":{"Windows":{"cloudStorage":{"enabled":true,"locations":[
        {"name":"saves","location":"<?SAVED_GAMES?>/CD Projekt Red/Cyberpunk 2077"},
        {"name":"../evil","location":"<?INSTALL?>"}]}}}}"#
        .into();
    let found = locations(&gog, &client).unwrap().unwrap();
    assert_eq!(
        found,
        [Location { name: "saves".into(), path: "<?SAVED_GAMES?>/CD Projekt Red/Cyberpunk 2077".into() }]
    );
    *gog.settings.lock().unwrap() =
        r#"{"content":{"Windows":{"cloudStorage":{"enabled":true,"locations":[]}}}}"#.into();
    let default = locations(&gog, &client).unwrap().unwrap();
    assert_eq!(default[0].name, "__default");
    assert!(default[0].path.contains("/Galaxy/Applications/53185703456489012/Storage/Shared/Files"));
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn a_place_gog_names_is_found_in_the_games_own_windows() {
    let root = folder("resolve");
    let (install, user) = (root.join("GOG Games").join("Tyrian 2000"), root.join("users").join("steamuser"));
    std::fs::create_dir_all(install.join("Cloud_Saves")).unwrap();
    // Spelt otherwise on disk: found as it is there.
    assert_eq!(resolve("<?INSTALL?>/cloud_saves", &install, &user), Some(install.join("Cloud_Saves")));
    assert_eq!(
        resolve("<?SAVED_GAMES?>\\Studio\\Game", &install, &user),
        Some(user.join("Saved Games").join("Studio").join("Game"))
    );
    assert_eq!(
        resolve("<?APPLICATION_DATA_LOCAL_LOW?>/A", &install, &user),
        Some(user.join("AppData").join("LocalLow").join("A"))
    );
    for odd in ["<?INSTALL?>/../../etc", "<?UNKNOWN?>/x", "C:\\Games\\x", "/etc/passwd", "<?INSTALL?>/C:/x"] {
        assert_eq!(resolve(odd, &install, &user), None, "{odd}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_games_own_key_is_asked_for_with_the_lasting_one() {
    let gog = Gog::default();
    let client = client_of(&gog, &folder("key"), 7).unwrap().unwrap();
    assert_eq!(game_key(&gog, &client, "LASTING").unwrap(), ("GAME-KEY".into(), "48628349957132247".into()));
    let refused = game_key(&gog, &client, "OLD").unwrap_err().to_string();
    assert!(refused.contains("Sign in to GOG again") && !refused.contains("OLD"), "{refused}");
}

fn moved(sent: usize, fetched: usize) -> impl Fn(&Synced) -> bool {
    move |synced| matches!(synced, Synced::Moved { sent: s, fetched: f, .. } if *s == sent && *f == fetched)
}

fn put_there(gog: &Gog, name: &str, bytes: &[u8]) {
    gog.files.lock().unwrap().insert(name.into(), (bytes.to_vec(), pack(bytes).1));
}

#[test]
fn saves_go_where_they_changed_and_never_both_ways_without_asking() {
    let root = folder("sync");
    let saves = root.join("game").join("cloud_saves");
    std::fs::create_dir_all(saves.join("slot 1")).unwrap();
    let places = vec![("saves".to_string(), saves.clone())];
    let (agreed, aside) = (root.join("agreed.json"), root.join("aside"));
    let gog = Gog::default();
    let now = "2026-12-06T12:00:00Z";
    let sync = |keep| super::sync(&gog, &cloud(), &places, &agreed, &aside, keep, now).unwrap();
    let save = saves.join("slot 1").join("game.sav");
    let read = || std::fs::read(&save).unwrap();
    let there = || gog.files.lock().unwrap()["saves/slot 1/game.sav"].0.clone();

    // Nothing anywhere.
    assert!(moved(0, 0)(&sync(Keep::Ask)));
    let looked = |gog: &Gog| look(gog, &cloud(), &places, &agreed).unwrap();
    assert_eq!((looked(&gog).here, looked(&gog).there), (0, 0));
    // Saved here: looked at (nothing sent by looking), then sent, under its place's name.
    std::fs::write(&save, b"level 1").unwrap();
    let before = looked(&gog);
    assert_eq!((before.here, before.there, before.changes.here.len()), (1, 0, 1));
    assert!(gog.writes().is_empty());
    assert!(moved(1, 0)(&sync(Keep::Ask)));
    assert_eq!(there(), b"level 1");
    assert!(gog.writes()[0].ends_with("/saves/slot%201/game.sav"), "{:?}", gog.writes());
    // The same again: nothing is sent.
    assert!(moved(0, 0)(&sync(Keep::Ask)));
    assert_eq!(gog.writes().len(), 1);

    // Played elsewhere: fetched, and what was here copied aside first.
    put_there(&gog, "saves/slot 1/game.sav", b"level 5");
    let Synced::Moved { sent: 0, fetched: 1, kept_aside: Some(copy) } = sync(Keep::Ask) else { panic!("not fetched") };
    assert_eq!(read(), b"level 5");
    assert_eq!(std::fs::read(copy.join("here").join("saves").join("slot 1").join("game.sav")).unwrap(), b"level 1");

    // Both changed since they agreed: nothing moves until the person says.
    std::fs::write(&save, b"level 6 here").unwrap();
    put_there(&gog, "saves/slot 1/game.sav", b"level 6 there");
    assert_eq!(sync(Keep::Ask), Synced::BothChanged { files: 1 });
    assert_eq!((read(), there()), (b"level 6 here".to_vec(), b"level 6 there".to_vec()));
    // After the game ends, only what changed here alone is sent: nothing, here.
    assert!(moved(0, 0)(&sync(Keep::SendOnly)));
    assert_eq!(sync(Keep::Ask), Synced::BothChanged { files: 1 }, "nothing was taken as agreed meanwhile");
    // The person keeps the cloud's: fetched, theirs copied aside.
    let Synced::Moved { fetched: 1, kept_aside: Some(copy), .. } = sync(Keep::TheCloud) else { panic!() };
    assert_eq!(read(), b"level 6 there");
    assert_eq!(
        std::fs::read(copy.join("here").join("saves").join("slot 1").join("game.sav")).unwrap(),
        b"level 6 here"
    );
    assert!(moved(0, 0)(&sync(Keep::Ask)));

    // Or this device's, another time: sent, and the cloud's copied here first.
    std::fs::write(&save, b"level 7 here").unwrap();
    put_there(&gog, "saves/slot 1/game.sav", b"level 7 there");
    let Synced::Moved { sent: 1, kept_aside: Some(copy), .. } = sync(Keep::ThisDevice) else { panic!() };
    assert_eq!(there(), b"level 7 here");
    assert_eq!(
        std::fs::read(copy.join("cloud").join("saves").join("slot 1").join("game.sav")).unwrap(),
        b"level 7 there"
    );
    assert!(moved(0, 0)(&sync(Keep::Ask)));

    // Nothing is removed on either side: a save gone from here stays in the cloud,
    // and is no change.
    std::fs::remove_file(&save).unwrap();
    assert!(moved(0, 0)(&sync(Keep::Ask)));
    assert!(gog.files.lock().unwrap().contains_key("saves/slot 1/game.sav"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_choice_settles_everything_so_the_next_start_is_not_held_up() {
    // Both changed on one file; and the cloud also has a file this device has none
    // of, and this device a file the cloud has none of.
    let root = folder("settles");
    let saves = root.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("a.sav"), b"a here").unwrap();
    std::fs::write(saves.join("mine.sav"), b"only here").unwrap();
    let gog = Gog::holding(&[("saves/a.sav", b"a there"), ("saves/theirs.sav", b"only there")]);
    let places = vec![("saves".to_string(), saves.clone())];
    let (agreed, aside) = (root.join("agreed.json"), root.join("aside"));
    let sync = |keep| super::sync(&gog, &cloud(), &places, &agreed, &aside, keep, "now").unwrap();
    assert_eq!(sync(Keep::Ask), Synced::BothChanged { files: 1 });
    // Kept this device's: that decides the file that changed on both, and only it.
    // The others go where they always would: this device's own new file up, the
    // cloud's own new file here. And all is settled.
    assert!(moved(2, 1)(&sync(Keep::ThisDevice)));
    assert_eq!(gog.files.lock().unwrap()["saves/a.sav"].0, b"a here");
    assert_eq!(std::fs::read(saves.join("theirs.sav")).unwrap(), b"only there");
    assert!(moved(0, 0)(&sync(Keep::Ask)), "settled: the next start is not held up");
    // Played again here: sent, with nothing in the way.
    std::fs::write(saves.join("a.sav"), b"a here, later").unwrap();
    assert!(moved(1, 0)(&sync(Keep::SendOnly)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_same_saves_on_both_sides_are_no_disagreement() {
    // A new device with the same saves the cloud has (copied over by hand, or
    // played before Crumpet Store knew the game), with names in other capitals: compared,
    // and agreed, with nothing moved.
    let root = folder("same");
    let saves = root.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("Slot1.SAV"), b"same").unwrap();
    let gog = Gog::holding(&[("saves/slot1.sav", b"same")]);
    let places = vec![("saves".to_string(), saves.clone())];
    let (agreed, aside) = (root.join("agreed.json"), root.join("aside"));
    let sync = |keep| super::sync(&gog, &cloud(), &places, &agreed, &aside, keep, "now").unwrap();
    assert!(moved(0, 0)(&sync(Keep::Ask)));
    assert!(gog.writes().is_empty() && !aside.exists());
    // Changed there later: written over this device's own file, spelt as it is here.
    put_there(&gog, "saves/slot1.sav", b"newer");
    assert!(moved(0, 1)(&sync(Keep::Ask)));
    assert_eq!(std::fs::read(saves.join("Slot1.SAV")).unwrap(), b"newer");
    assert_eq!(std::fs::read_dir(&saves).unwrap().count(), 1, "not a second file beside it");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_save_for_a_place_this_device_has_not_holds_nothing_up() {
    // The cloud has saves of a place only another system has (a Mac's own folder).
    let root = folder("elsewhere");
    let saves = root.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("a.sav"), b"here").unwrap();
    let gog = Gog::holding(&[("mac_saves/a.sav", b"on a mac")]);
    let places = vec![("saves".to_string(), saves.clone())];
    let (agreed, aside) = (root.join("agreed.json"), root.join("aside"));
    let sync = |keep| super::sync(&gog, &cloud(), &places, &agreed, &aside, keep, "now").unwrap();
    assert!(moved(1, 0)(&sync(Keep::Ask)));
    std::fs::write(saves.join("a.sav"), b"here, later").unwrap();
    assert!(moved(1, 0)(&sync(Keep::Ask)), "never held up by the other place's file");
    assert_eq!(gog.files.lock().unwrap()["mac_saves/a.sav"].0, b"on a mac", "and it is left as it is");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_file_here_that_was_not_taken_for_a_save_is_copied_before_it_is_replaced() {
    // This device has a file Crumpet Store does not send (here, a link's place is taken by
    // a file it cannot read as a save: a name the cloud would not take), and the
    // cloud has a file of the same name: whatever is there is copied first.
    let root = folder("not-taken");
    let saves = root.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    let big = saves.join("world.sav");
    std::fs::write(&big, b"newest progress").unwrap();
    let places = vec![("saves".to_string(), saves.clone())];
    let gog = Gog::holding(&[("saves/world.sav", b"older")]);
    let (agreed, aside) = (root.join("agreed.json"), root.join("aside"));
    // As if this device's file were not taken for a save: the cloud's comes here.
    let remote = list(&gog, &cloud()).unwrap();
    let pairs = pairs(&places, &[], &remote);
    assert!(pairs["saves/world.sav"].here.is_none());
    let Synced::Moved { fetched: 1, kept_aside: Some(copy), .. } =
        super::sync(&gog, &cloud(), &places, &agreed, &aside, Keep::TheCloud, "now").unwrap()
    else {
        panic!()
    };
    assert_eq!(std::fs::read(copy.join("here").join("saves").join("world.sav")).unwrap(), b"newest progress");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_time_is_written_as_gogs_programs_write_it() {
    assert_eq!(utc_time(0), "1970-01-01T00:00:00Z");
    assert_eq!(utc_time(1_765_022_461), "2025-12-06T12:01:01Z");
    assert_eq!(utc_time(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(utc_time(1_798_761_599), "2026-12-31T23:59:59Z");
}

#[test]
fn a_sync_cut_short_leaves_no_false_disagreement() {
    let root = folder("cut");
    let saves = root.join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    for name in ["a.sav", "b.sav", "c.sav"] {
        std::fs::write(saves.join(name), name).unwrap();
    }
    let gog = Gog::default();
    *gog.fail_after.lock().unwrap() = Some(2);
    let places = vec![("saves".to_string(), saves.clone())];
    let (agreed, aside) = (root.join("agreed.json"), root.join("aside"));
    assert!(super::sync(&gog, &cloud(), &places, &agreed, &aside, Keep::Ask, "now").is_err());
    *gog.fail_after.lock().unwrap() = None;
    // What was sent before it failed is known to be in step: only the rest goes.
    assert!(moved(1, 0)(&super::sync(&gog, &cloud(), &places, &agreed, &aside, Keep::Ask, "now").unwrap()));
    let _ = std::fs::remove_dir_all(&root);
}

// (A folder's own time is set by opening it, which Windows does not do.)
#[cfg(unix)]
#[test]
fn copies_put_aside_are_kept_for_a_month_and_the_newest_ten_always() {
    let root = folder("copies");
    let aside = root.join("aside");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let day = 24 * 60 * 60 * 1000u128;
    // Twelve old ones, and three from this week; each folder's own time as old as
    // its name says. And one whose name says it is old but whose folder is new (the
    // clock was once set back): kept.
    let made = |age: u128| {
        let copy = aside.join(format!("{:020}", now - age * day));
        std::fs::create_dir_all(&copy).unwrap();
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_millis((now - age * day) as u64);
        std::fs::File::open(&copy).unwrap().set_modified(when).unwrap();
    };
    for age in (41..53).chain(1..4) {
        made(age);
    }
    std::fs::create_dir_all(aside.join(format!("{:020}", now - 60 * day))).unwrap();
    Copies { into: aside.clone(), stamp: None }.prune();
    let left: Vec<u128> = std::fs::read_dir(&aside)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().parse().unwrap())
        .collect();
    assert_eq!(left.len(), 11, "the newest ten, and the one whose folder is new");
    assert_eq!(left.iter().filter(|made| now - **made < 30 * day).count(), 3, "this week's are all there");
    assert!(left.contains(&(now - 60 * day)));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn nothing_from_the_cloud_is_written_through_a_link_out_of_the_save_folder() {
    let root = folder("link");
    let (saves, elsewhere) = (root.join("saves"), root.join("elsewhere"));
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, saves.join("sub")).unwrap();
    let places = vec![("saves".to_string(), saves.clone())];
    assert!(write_beside(&places, &saves.join("sub").join("x.sav"), b"x").is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    write_beside(&places, &saves.join("deeper").join("x.sav"), b"x").unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_name_from_the_cloud_never_leads_out_of_the_save_folder() {
    let places = vec![("saves".to_string(), PathBuf::from("/home/p/game/saves"))];
    assert_eq!(place_of(&places, "saves/a/b.sav"), Some(PathBuf::from("/home/p/game/saves/a/b.sav")));
    for odd in ["saves/../x", "saves/a/../../x", "other/x", "saves", "saves/", "saves/a\\..\\x", "saves/C:x"] {
        assert_eq!(place_of(&places, odd), None, "{odd}");
    }
}
