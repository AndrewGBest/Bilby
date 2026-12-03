use super::*;

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("bilby-apt-pin-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const BACKPORTS: &str = "-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA512\n\nOrigin: Debian Backports\nLabel: Debian Backports\nSuite: bookworm-backports\nCodename: bookworm-backports\nNotAutomatic: yes\nButAutomaticUpgrades: yes\nComponents: main contrib\nSHA256:\n 0123 1234 main/binary-amd64/Packages\n-----BEGIN PGP SIGNATURE-----\nNotAutomatic: no\n";

#[test]
fn an_archive_says_what_it_is_in_its_release_file() {
    let d = dir("archive");
    std::fs::write(d.join("deb.debian.org_debian_dists_bookworm-backports_InRelease"), BACKPORTS).unwrap();
    let archive = archive_of(&d, "deb.debian.org_debian_dists_bookworm-backports_main_binary-amd64_Packages");
    assert_eq!(archive.host, "deb.debian.org");
    assert_eq!((archive.suite.as_str(), archive.component.as_str()), ("bookworm-backports", "main"));
    assert!(archive.not_automatic && archive.but_automatic_upgrades, "the signature's lines are not read as fields");
    assert_eq!(priority(&[], "ripgrep", &archive), 100, "backports: only what is asked for from it");
    // No Release file beside the list: an ordinary archive.
    let plain = archive_of(&d, "ppa.launchpadcontent.net_x_ppa_ubuntu_dists_noble_main_binary-amd64_Packages");
    assert_eq!(priority(&[], "ripgrep", &plain), 500);
}

#[test]
fn the_persons_pins_are_read_as_apt_reads_them() {
    let d = dir("prefs");
    std::fs::create_dir_all(d.join("preferences.d")).unwrap();
    std::fs::write(
        d.join("preferences"),
        "Package: *\nPin: release a=bookworm-backports\nPin-Priority: 990\n\n# a comment\nPackage: firefox*\nPin: origin packages.mozilla.org\nPin-Priority: 1000\n",
    )
    .unwrap();
    std::fs::write(
        d.join("preferences.d").join("no-snap.pref"),
        "Package: snapd\nPin: release a=*\nPin-Priority: -10\n",
    )
    .unwrap();
    std::fs::write(d.join("preferences.d").join("ignored.bak"), "Package: *\nPin: release a=noble\nPin-Priority: 1\n")
        .unwrap();
    let pins = read_preferences(&d);
    assert_eq!(pins.len(), 3, "a file with another extension is not read: {pins:?}");
    let backports = Archive { suite: "bookworm-backports".into(), not_automatic: true, ..Archive::default() };
    assert_eq!(priority(&pins, "ripgrep", &backports), 990);
    let mozilla = Archive { host: "packages.mozilla.org".into(), ..Archive::default() };
    assert_eq!(priority(&pins, "firefox-esr", &mozilla), 1000, "a pin naming the package (a name ending in *)");
    assert_eq!(priority(&pins, "thunderbird", &mozilla), 500, "nothing pinned for it there");
    // "a=*" is any archive: snapd is never installed from anywhere.
    assert_eq!(priority(&pins, "snapd", &Archive { suite: "noble".into(), ..Archive::default() }), -10);
    assert!(
        glob("noble*", "noble-updates")
            && glob("*-backports", "oldstable-backports")
            && !glob("noble", "noble-updates")
    );
    assert!(!glob("/^noble/", "noble"), "apt's regular expressions are not read");
}
