//! A small, entirely fictional catalog served through the same [`Http`] interface and in
//! the same JSON shapes as the real GitHub and AUR APIs. It lets the app, the tests and
//! screenshots run with no network, while exercising the real parsing and filtering
//! code. None of these projects exist.

use crate::error::{Error, Result};
use crate::http::{hex, Http};
use crate::index::{Index, IndexEntry};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

struct DemoApp {
    owner: &'static str,
    repo: &'static str,
    name: &'static str,
    summary: &'static str,
    stars: u64,
    license: &'static str,
    category: &'static str,
    tv: bool,
    os: &'static [&'static str],
    /// Newest first: (tag, date, files).
    releases: &'static [(&'static str, &'static str, &'static [&'static str])],
}

const APPS: &[DemoApp] = &[
    DemoApp {
        owner: "tidewave",
        repo: "tidewave",
        name: "Tidewave",
        summary: "Music player for local libraries and self-hosted servers.",
        stars: 31_400,
        license: "GPL-3.0",
        category: "Media",
        tv: true,
        os: &["windows", "linux", "macos", "android", "ios"],
        releases: &[(
            "v3.4.0",
            "2026-11-02",
            &[
                "Tidewave-3.4.0-x64.msi",
                "Tidewave-3.4.0-arm64.msi",
                "Tidewave-3.4.0-x64-portable.zip",
                "Tidewave-3.4.0-universal.dmg",
                "Tidewave-3.4.0-x86_64.AppImage",
                "Tidewave-3.4.0-aarch64.AppImage",
                "tidewave_3.4.0_amd64.deb",
                "tidewave_3.4.0_arm64.deb",
                "tidewave-3.4.0-1.x86_64.rpm",
                "tidewave-3.4.0-linux-x86_64.tar.gz",
                "tidewave-3.4.0-arm64-v8a.apk",
                "tidewave-3.4.0-armeabi-v7a.apk",
                "tidewave-3.4.0-x86_64.apk",
                "tidewave-3.4.0-androidtv-arm64-v8a.apk",
                "tidewave-3.4.0-androidtv-armeabi-v7a.apk",
                "Tidewave-3.4.0.ipa",
                "SHA256SUMS",
                "tidewave-3.4.0-src.tar.gz",
            ],
        )],
    },
    DemoApp {
        owner: "lumen-labs",
        repo: "lumen",
        name: "Lumen",
        summary: "Fast, keyboard-driven text editor with built-in language servers.",
        stars: 48_200,
        license: "MIT",
        category: "Developer tools",
        tv: false,
        os: &["windows", "linux", "macos"],
        releases: &[(
            "v0.19.2",
            "2026-11-10",
            &[
                "Lumen-0.19.2-x64-Setup.exe",
                "Lumen-0.19.2-arm64-Setup.exe",
                "Lumen-0.19.2-win-x64.zip",
                "Lumen-0.19.2-arm64.dmg",
                "Lumen-0.19.2-x64.dmg",
                "Lumen-0.19.2-x86_64.AppImage",
                "Lumen-0.19.2-x86_64.AppImage.zsync",
                "lumen_0.19.2_amd64.deb",
                "lumen_0.19.2_arm64.deb",
                "lumen-0.19.2-1.x86_64.rpm",
                "lumen-0.19.2-1.aarch64.rpm",
                "lumen-0.19.2-1-x86_64.pkg.tar.zst",
                "lumen-0.19.2-x86_64-unknown-linux-musl.tar.gz",
                "checksums.txt",
            ],
        )],
    },
    DemoApp {
        owner: "kestrel-sh",
        repo: "kestrel",
        name: "Kestrel",
        summary: "A friendly prompt for any shell, written in Rust.",
        stars: 22_900,
        license: "Apache-2.0",
        category: "Developer tools",
        tv: false,
        os: &["windows", "linux", "macos"],
        releases: &[
            (
                "v1.21.0",
                "2026-10-28",
                &[
                    "kestrel-x86_64-unknown-linux-gnu.tar.gz",
                    "kestrel-x86_64-unknown-linux-musl.tar.gz",
                    "kestrel-aarch64-unknown-linux-gnu.tar.gz",
                    "kestrel-arm-unknown-linux-gnueabihf.tar.gz",
                    "kestrel-x86_64-pc-windows-msvc.zip",
                    "kestrel-aarch64-pc-windows-msvc.zip",
                    "kestrel-i686-pc-windows-msvc.zip",
                    "kestrel-x86_64-unknown-freebsd.tar.gz",
                    "kestrel-x86_64-unknown-linux-gnu.tar.gz.sha256",
                ],
            ),
            (
                "v1.20.0",
                "2026-09-14",
                &[
                    "kestrel-x86_64-unknown-linux-gnu.tar.gz",
                    "kestrel-aarch64-unknown-linux-gnu.tar.gz",
                    "kestrel-x86_64-apple-darwin.tar.gz",
                    "kestrel-aarch64-apple-darwin.tar.gz",
                    "kestrel-x86_64-pc-windows-msvc.zip",
                ],
            ),
        ],
    },
    DemoApp {
        owner: "glacier-tools",
        repo: "glacier",
        name: "Glacier",
        summary: "Encrypted, incremental backups to any storage.",
        stars: 17_300,
        license: "BSD-2-Clause",
        category: "Developer tools",
        tv: false,
        os: &["windows", "linux", "macos"],
        releases: &[(
            "v2.8.1",
            "2026-10-03",
            &[
                "glacier_2.8.1_linux_amd64.tar.gz",
                "glacier_2.8.1_linux_arm64.tar.gz",
                "glacier_2.8.1_linux_armv7.tar.gz",
                "glacier_2.8.1_linux_ppc64le.tar.gz",
                "glacier_2.8.1_linux_riscv64.tar.gz",
                "glacier_2.8.1_darwin_amd64.tar.gz",
                "glacier_2.8.1_darwin_arm64.tar.gz",
                "glacier_2.8.1_windows_amd64.zip",
                "glacier_2.8.1_windows_arm64.zip",
                "glacier_2.8.1_freebsd_amd64.tar.gz",
                "glacier_2.8.1_amd64.deb",
                "glacier_2.8.1_arm64.deb",
                "glacier-2.8.1.x86_64.rpm",
                "glacier_2.8.1_checksums.txt",
            ],
        )],
    },
    DemoApp {
        owner: "relay-app",
        repo: "relay",
        name: "Relay",
        summary: "Send files between nearby devices without the cloud.",
        stars: 54_800,
        license: "MIT",
        category: "Utilities",
        tv: false,
        os: &["windows", "linux", "macos", "android"],
        releases: &[(
            "v1.16.0",
            "2026-11-12",
            &[
                "Relay-1.16.0-windows-x86-64.exe",
                "Relay-1.16.0-windows-x86-64.zip",
                "Relay-1.16.0-macos-universal.dmg",
                "Relay-1.16.0-linux-x86-64.AppImage",
                "Relay-1.16.0-linux-x86-64.deb",
                "Relay-1.16.0-linux-arm-64.deb",
                "Relay-1.16.0-linux-x86-64.tar.gz",
                "Relay-1.16.0-android-arm64v8.apk",
                "Relay-1.16.0-android-armv7.apk",
                "Relay-1.16.0-android-x64.apk",
            ],
        )],
    },
    DemoApp {
        owner: "driftnotes",
        repo: "drift",
        name: "Drift",
        summary: "Markdown notes that sync through any folder you choose.",
        stars: 9_640,
        license: "AGPL-3.0",
        category: "Utilities",
        tv: false,
        os: &["windows", "linux", "macos", "android", "ios"],
        releases: &[(
            "v2.2.0",
            "2026-08-30",
            &[
                "Drift-Setup-2.2.0.exe",
                "Drift-2.2.0-universal.dmg",
                "Drift-2.2.0.AppImage",
                "Drift-2.2.0-arm64.AppImage",
                "drift_2.2.0_amd64.deb",
                "Drift-2.2.0.flatpak",
                "drift-2.2.0-universal.apk",
                "Drift-2.2.0.ipa",
                "latest.yml",
                "latest-mac.yml",
            ],
        )],
    },
    DemoApp {
        owner: "openfern",
        repo: "fern-launcher",
        name: "Fern Launcher",
        summary: "A minimal, distraction-free home screen.",
        stars: 4_120,
        license: "GPL-3.0",
        category: "Utilities",
        tv: false,
        os: &["android"],
        releases: &[("v0.9.3", "2026-10-19", &["fern-launcher-0.9.3.apk", "fern-launcher-0.9.3.apk.asc"])],
    },
    DemoApp {
        owner: "marquee-tv",
        repo: "marquee",
        name: "Marquee",
        summary: "Media center for the big screen: your library, ten feet away.",
        stars: 12_700,
        license: "GPL-2.0",
        category: "Media",
        tv: true,
        os: &["windows", "linux", "android"],
        releases: &[(
            "v21.1",
            "2026-11-05",
            &[
                "marquee-21.1-androidtv-arm64-v8a.apk",
                "marquee-21.1-androidtv-armeabi-v7a.apk",
                "marquee-21.1-x86_64.AppImage",
                "marquee-21.1-x64-setup.exe",
                "marquee-21.1.flatpak",
            ],
        )],
    },
    DemoApp {
        owner: "couchplay",
        repo: "couchplay",
        name: "Couchplay",
        summary: "Stream games from your PC to any screen, controller first.",
        stars: 15_900,
        license: "GPL-3.0",
        category: "Media",
        tv: true,
        os: &["windows", "linux", "macos", "android"],
        releases: &[(
            "v6.1.0",
            "2026-09-21",
            &[
                "Couchplay-6.1.0-x64.exe",
                "Couchplay-6.1.0-arm64.exe",
                "Couchplay-6.1.0.dmg",
                "Couchplay-6.1.0-x86_64.AppImage",
                "couchplay-6.1.0-android-universal.apk",
                "couchplay-6.1.0-android-tv-universal.apk",
                "Couchplay-6.1.0.apks",
            ],
        )],
    },
    DemoApp {
        owner: "skyline-tv",
        repo: "atlas",
        name: "Atlas",
        summary: "Live TV and programme guide for your own playlists.",
        stars: 3_380,
        license: "MIT",
        category: "Media",
        tv: true,
        os: &["android"],
        releases: &[(
            "v4.0.2",
            "2026-07-11",
            &["atlas-4.0.2-leanback-arm64-v8a.apk", "atlas-4.0.2-leanback-armeabi-v7a.apk"],
        )],
    },
    // One whose makers hand it out by torrent only: for what a torrent started
    // from a project's page leads to.
    DemoApp {
        owner: "mapstack",
        repo: "mapstack",
        name: "Mapstack",
        summary: "Offline maps of the whole world, handed out by torrent.",
        stars: 2_140,
        license: "GPL-3.0",
        category: "Utilities",
        tv: false,
        os: &["linux"],
        releases: &[("v5.0.0", "2026-10-02", &["Mapstack-5.0.0-x86_64.AppImage.torrent"])],
    },
    DemoApp {
        owner: "winspect",
        repo: "winspect",
        name: "Winspect",
        summary: "Tiling, snapping and a system monitor for Windows.",
        stars: 7_050,
        license: "MIT",
        category: "Utilities",
        tv: false,
        os: &["windows"],
        releases: &[(
            "v0.77",
            "2026-10-30",
            &["Winspect-0.77-x64.msix", "Winspect-0.77-arm64.msix", "WinspectSetup-0.77-x64.exe"],
        )],
    },
    DemoApp {
        owner: "barley",
        repo: "barley",
        name: "Barley",
        summary: "Menu bar system monitor for macOS.",
        stars: 5_210,
        license: "MIT",
        category: "Utilities",
        tv: false,
        os: &["macos"],
        releases: &[("v2.11.4", "2026-11-01", &["Barley-2.11.4.dmg", "Barley.app.zip"])],
    },
];

/// Projects that exist in the demo "GitHub" but are not featured: an abandoned one and
/// one that has only ever published pre-releases.
const UNLISTED: &[DemoApp] = &[
    // The browser websites open in on a TV. The store fetches it by name when a
    // website is added and it is not there, so the demo "GitHub" has it too.
    DemoApp {
        owner: "AndrewGBest",
        repo: "Longboard",
        name: "Longboard",
        summary: "A web browser for the TV, driven with a remote.",
        stars: 1,
        license: "GPL-3.0",
        category: "Utilities",
        tv: true,
        os: &["linux"],
        releases: &[("v0.3.16", "2026-11-21", &["Longboard-x86_64.AppImage", "Longboard-arm64.AppImage"])],
    },
    DemoApp {
        owner: "oldtimer",
        repo: "relic",
        name: "Relic",
        summary: "A calculator from another era.",
        stars: 812,
        license: "MIT",
        category: "Utilities",
        tv: false,
        os: &["linux", "windows"],
        releases: &[("v1.4.2", "2021-03-09", &["relic-1.4.2-x86_64.AppImage", "relic-1.4.2-setup.exe"])],
    },
    DemoApp {
        owner: "edge-labs",
        repo: "nightjar",
        name: "Nightjar",
        summary: "Experimental window compositor.",
        stars: 2_310,
        license: "MIT",
        category: "Utilities",
        tv: false,
        os: &["linux"],
        releases: &[("v0.9.0-beta.3", "2026-11-15", &["nightjar-0.9.0-beta.3-x86_64.AppImage"])],
    },
];

fn all_apps() -> impl Iterator<Item = &'static DemoApp> {
    APPS.iter().chain(UNLISTED.iter())
}

/// A fictional project hosted on Codeberg: found by search, not featured.
const CODEBERG: &[DemoApp] = &[DemoApp {
    owner: "fernleaf",
    repo: "fernleaf",
    name: "Fernleaf",
    summary: "Plain-text notes that sync through any folder.",
    stars: 1_840,
    license: "GPL-3.0-or-later",
    category: "Utilities",
    tv: false,
    os: &["windows", "linux", "macos", "android"],
    releases: &[(
        "v1.6.0",
        "2026-10-19",
        &[
            "fernleaf-1.6.0-x86_64.AppImage",
            "fernleaf_1.6.0_amd64.deb",
            "fernleaf-1.6.0-aarch64.AppImage",
            "fernleaf-1.6.0-windows-x64-setup.exe",
            "fernleaf-1.6.0-macos-universal.dmg",
            "fernleaf-1.6.0-arm64-v8a.apk",
            "fernleaf-1.6.0-armeabi-v7a.apk",
        ],
    )],
}];

fn forgejo_repo_json(app: &DemoApp) -> Value {
    json!({
        "name": app.repo,
        "full_name": format!("{}/{}", app.owner, app.repo),
        "owner": { "login": app.owner },
        "description": app.summary,
        "html_url": format!("https://codeberg.org/{}/{}", app.owner, app.repo),
        "stars_count": app.stars,
        "fork": false,
        "archived": false,
    })
}

fn forgejo_releases_json(app: &DemoApp) -> Value {
    Value::Array(
        app.releases
            .iter()
            .map(|(tag, date, files)| {
                json!({
                    "tag_name": tag,
                    "draft": false,
                    "prerelease": false,
                    "published_at": format!("{date}T12:00:00Z"),
                    "body": format!("## What's new in {} {tag}\n\n- Faster sync\n- Fixes for reported crashes\n\n(Fictional release notes: this is demo data.)", app.name),
                    "assets": files.iter().map(|f| json!({
                        "name": f,
                        "size": fake_size(f),
                        "browser_download_url": format!("https://codeberg.org/{}/{}/releases/download/{tag}/{f}", app.owner, app.repo),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

struct DemoAurPackage {
    name: &'static str,
    version: &'static str,
    summary: &'static str,
    votes: u64,
    maintainer: &'static str,
    out_of_date: bool,
}

const AUR: &[DemoAurPackage] = &[
    DemoAurPackage {
        name: "lumen-bin",
        version: "0.19.2-1",
        summary: "Fast, keyboard-driven text editor (prebuilt binary)",
        votes: 412,
        maintainer: "ostrich",
        out_of_date: false,
    },
    DemoAurPackage {
        name: "lumen-git",
        version: "0.19.2.r41.g3f2c9ab-1",
        summary: "Fast, keyboard-driven text editor (development version)",
        votes: 96,
        maintainer: "ostrich",
        out_of_date: false,
    },
    DemoAurPackage {
        name: "kestrel-git",
        version: "1.21.0.r7.g88a1b0e-1",
        summary: "A friendly prompt for any shell (development version)",
        votes: 58,
        maintainer: "magpie",
        out_of_date: false,
    },
    DemoAurPackage {
        name: "tidewave",
        version: "3.4.0-1",
        summary: "Music player for local libraries and self-hosted servers",
        votes: 233,
        maintainer: "heron",
        out_of_date: false,
    },
    DemoAurPackage {
        name: "quillfeed",
        version: "1.8.0-2",
        summary: "Terminal feed reader with offline sync",
        votes: 187,
        maintainer: "wren",
        out_of_date: true,
    },
];

/// Contents of every demo download.
const PAYLOAD: &[u8] = b"bilby demo payload\n";
/// What a fictional `.torrent` file holds: a real torrent file, small, since Bilby
/// reads one (and checks it against its checksum) before a client is handed it.
const TORRENT_FILE: &[u8] = b"d8:announce30:udp://tracker.example.org:13374:infod6:lengthi300e4:name9:Demo file12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";

/// What a fictional release file holds.
fn payload_of(name: &str) -> &'static [u8] {
    if name.ends_with(".torrent") {
        TORRENT_FILE
    } else {
        PAYLOAD
    }
}

fn fake_size(name: &str) -> u64 {
    // Stable, plausible-looking sizes derived from the name.
    let h = name.bytes().fold(7u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64));
    let base = if name.ends_with(".tar.gz") || name.ends_with(".zip") { 6 } else { 38 };
    (base + h % 60) * 1024 * 1024 + h % 900_000
}

fn repo_json(app: &DemoApp) -> Value {
    json!({
        "name": app.repo,
        "full_name": format!("{}/{}", app.owner, app.repo),
        "owner": { "login": app.owner },
        "description": app.summary,
        "html_url": format!("https://github.com/{}/{}", app.owner, app.repo),
        "stargazers_count": app.stars,
        "license": { "spdx_id": app.license },
    })
}

fn releases_json(app: &DemoApp) -> Value {
    let digest = |file: &str| format!("sha256:{}", hex(&Sha256::digest(payload_of(file))));
    Value::Array(
        app.releases
            .iter()
            .map(|(tag, date, files)| {
                json!({
                    "tag_name": tag,
                    "draft": false,
                    "prerelease": tag.contains("beta") || tag.contains("-rc"),
                    "published_at": format!("{date}T12:00:00Z"),
                    "body": format!("## What's new in {} {tag}\n\n- Faster startup\n- Fixes for reported crashes\n- Updated translations\n\n(Fictional release notes: this is demo data.)", app.name),
                    "assets": files.iter().map(|f| json!({
                        "name": f,
                        "size": fake_size(f),
                        "browser_download_url": format!("https://github.com/{}/{}/releases/download/{tag}/{f}", app.owner, app.repo),
                        "digest": digest(f),
                        // Roughly what a project with this many stars sees per file.
                        "download_count": app.stars * 3 + fake_size(f) % 977,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

fn aur_json(p: &DemoAurPackage) -> Value {
    json!({
        "Name": p.name, "PackageBase": p.name, "Version": p.version, "Description": p.summary,
        "URL": "https://example.invalid/", "NumVotes": p.votes, "Popularity": 1.0, "Maintainer": p.maintainer,
        "OutOfDate": if p.out_of_date { json!(1_792_000_000i64) } else { Value::Null }, "LastModified": 1_793_000_000i64, "URLPath": format!("/cgit/aur.git/snapshot/{}.tar.gz", p.name),
        "License": ["MIT"],
    })
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() && s.is_char_boundary(i + 1) && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn matches(query: &str, haystacks: &[&str]) -> bool {
    let q = query.to_lowercase();
    q.split_whitespace().all(|word| haystacks.iter().any(|h| h.to_lowercase().contains(word)))
}

/// A PNG that looks like an app window, so the demo has something to show where a real
/// project would have screenshots. `variant` changes the layout, `seed` the colour.
fn mock_screenshot(seed: u32, variant: usize) -> Vec<u8> {
    const W: usize = 800;
    const H: usize = 500;
    let hue = [(0x5b, 0x8d, 0xef), (0xe0, 0x6c, 0x9f), (0x3f, 0xb5, 0xa3), (0xe2, 0xa0, 0x3f), (0x9b, 0x7b, 0xe8)]
        [seed as usize % 5];
    let mut pixels = vec![0u8; W * H * 3];
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, c: (u8, u8, u8)| {
        for y in y0..y1.min(H) {
            for x in x0..x1.min(W) {
                let i = (y * W + x) * 3;
                pixels[i..i + 3].copy_from_slice(&[c.0, c.1, c.2]);
            }
        }
    };
    fill(0, 0, W, H, (0x1b, 0x1e, 0x26));
    fill(0, 0, W, 44, (0x25, 0x29, 0x33));
    fill(16, 14, 136, 30, hue);
    match variant % 3 {
        1 => {
            // A sidebar and a list.
            fill(0, 44, 190, H, (0x21, 0x24, 0x2d));
            for row in 0..6 {
                fill(18, 70 + row * 40, 150, 86 + row * 40, if row == 1 { hue } else { (0x3a, 0x3f, 0x4c) });
            }
            for row in 0..7 {
                fill(220, 74 + row * 56, 760, 114 + row * 56, (0x2a, 0x2e, 0x39));
                fill(236, 88 + row * 56, 420 + (row * 53) % 200, 100 + row * 56, (0x58, 0x5f, 0x70));
            }
        }
        2 => {
            // A grid of cards.
            for row in 0..2 {
                for col in 0..3 {
                    let (x, y) = (30 + col * 256, 74 + row * 206);
                    fill(x, y, x + 228, y + 180, (0x2a, 0x2e, 0x39));
                    fill(x, y, x + 228, y + 96, if (row + col) % 2 == 0 { hue } else { (0x3a, 0x3f, 0x4c) });
                    fill(x + 14, y + 116, x + 150, y + 130, (0x58, 0x5f, 0x70));
                }
            }
        }
        _ => {
            // A document.
            fill(140, 74, 660, H, (0x23, 0x27, 0x30));
            fill(180, 110, 480, 136, hue);
            for line in 0..11 {
                fill(180, 168 + line * 28, 620 - (line * 67) % 180, 180 + line * 28, (0x58, 0x5f, 0x70));
            }
        }
    }
    encode_png(W, H, &pixels)
}

/// A square picture that looks like an app icon: a coloured tile with a pale mark on it.
fn mock_icon(seed: u32) -> Vec<u8> {
    const S: usize = 128;
    let hue = [(0x5b, 0x8d, 0xef), (0xe0, 0x6c, 0x9f), (0x3f, 0xb5, 0xa3), (0xe2, 0xa0, 0x3f), (0x9b, 0x7b, 0xe8)]
        [seed as usize % 5];
    let mut pixels = vec![0u8; S * S * 3];
    for y in 0..S {
        for x in 0..S {
            let (dx, dy) = (x as i32 - 64, y as i32 - 64);
            let d = dx * dx + dy * dy;
            // A pale ring on the tile; which part is cut away depends on the seed.
            let ring = (26 * 26..=44 * 44).contains(&d)
                && !((seed.is_multiple_of(3) && dx > 0 && dy < 0) || (seed % 3 == 1 && dy > 12));
            let c = if ring { (0xf4, 0xf6, 0xfb) } else { hue };
            pixels[(y * S + x) * 3..(y * S + x) * 3 + 3].copy_from_slice(&[c.0, c.1, c.2]);
        }
    }
    encode_png(S, S, &pixels)
}

/// PNG: signature, IHDR, one IDAT of zlib-compressed rows (each led by filter 0), IEND.
fn encode_png(width: usize, height: usize, pixels: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for row in pixels.chunks(width * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut encoder, &raw).expect("writing to memory");
    let data = encoder.finish().expect("writing to memory");
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        png.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(body);
        png.extend_from_slice(kind);
        png.extend_from_slice(body);
        png.extend_from_slice(&crc.sum().to_be_bytes());
    };
    let mut header = Vec::new();
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    png
}

/// Fictional apps on Flathub.
struct DemoFlatpak {
    id: &'static str,
    name: &'static str,
    summary: &'static str,
    developer: &'static str,
    license: &'static str,
    version: &'static str,
    date_unix: u64,
    size: u64,
    installs: u64,
    /// Star counts, one to five, as the ratings service would report them.
    stars: [u32; 5],
}

const FLATPAKS: &[DemoFlatpak] = &[
    DemoFlatpak {
        id: "io.quillpad.Quillpad",
        name: "Quillpad",
        summary: "Notes and to-do lists that stay on your computer.",
        developer: "Quillpad contributors",
        license: "GPL-3.0-or-later",
        version: "4.2.0",
        date_unix: 1_793_750_400,
        size: 38_400_000,
        installs: 41_200,
        stars: [12, 9, 30, 160, 610],
    },
    DemoFlatpak {
        id: "org.sundial.Sundial",
        name: "Sundial",
        summary: "A calm calendar for your day and your week.",
        developer: "Sundial project",
        license: "MIT",
        version: "2.9.1",
        date_unix: 1_792_886_400,
        size: 21_900_000,
        installs: 8_300,
        stars: [4, 6, 18, 70, 122],
    },
    DemoFlatpak {
        id: "org.reelstudio.Reel",
        name: "Reel",
        summary: "Cut, join and title your home videos.",
        developer: "Reel Studio",
        license: "GPL-3.0-or-later",
        version: "1.14.0",
        date_unix: 1_794_268_800,
        size: 142_000_000,
        installs: 96_500,
        stars: [40, 35, 90, 300, 520],
    },
];

/// An app as Flathub's search and its lists describe it.
fn flatpak_hit(a: &DemoFlatpak) -> Value {
    json!({
        "app_id": a.id, "id": a.id.replace('.', "_"), "name": a.name, "summary": a.summary,
        "icon": format!("https://dl.flathub.org/media/{}/icon.png", a.id),
        "developer_name": a.developer, "project_license": a.license,
        "installs_last_month": a.installs, "arches": ["x86_64", "aarch64"],
        "verification_verified": a.installs > 10_000, "trending": a.installs as f64 / 1000.0 - 15.0,
        // As the real search writes them: the main one in lower case.
        "main_categories": flatpak_kinds(a.id)[0].to_lowercase(), "sub_categories": [flatpak_kinds(a.id)[1]],
    })
}

/// What kind of thing the made-up Flathub files each app as: a broad kind, then a
/// narrow one of its own making, so that the lists of real kinds stay as they were.
fn flatpak_kinds(id: &str) -> [&'static str; 2] {
    match id {
        "org.reelstudio.Reel" => ["AudioVideo", "HomeVideo"],
        _ => ["Office", "Organiser"],
    }
}

fn flatpak_appstream(app: &DemoFlatpak) -> Value {
    let media = format!("https://dl.flathub.org/media/{}", app.id);
    json!({
        "type": "desktop-application",
        "id": app.id,
        "name": app.name,
        "summary": app.summary,
        "description": format!("<p>{} {} is free software, made by volunteers.</p><p>What it does:</p><ul><li>Starts quickly</li><li>Works without an account</li><li>Keeps your data on your computer</li></ul><p>(Fictional app: this is demo data.)</p>", app.name, app.summary.trim_end_matches('.')),
        "developer_name": app.developer,
        "icon": format!("{media}/icon.png"),
        "project_license": app.license,
        "releases": [{ "version": app.version, "timestamp": app.date_unix.to_string(), "description": "<p>Changes:</p><ul><li>Faster to open</li><li>Fixes for reported problems</li></ul>" }],
        "screenshots": [
            { "sizes": [{ "width": "224", "src": format!("{media}/docs/screenshot-1-small.png") }, { "width": "752", "src": format!("{media}/docs/screenshot-1.png") }], "caption": "The main window" },
            { "sizes": [{ "width": "752", "src": format!("{media}/docs/screenshot-2.png") }] },
        ],
        "urls": { "homepage": format!("https://example.invalid/{}", app.name.to_lowercase()) },
        "metadata": { "flathub::verification::verified": if app.installs > 10_000 { "true" } else { "false" } },
        "categories": flatpak_kinds(app.id),
        // As Flathub works it out from the app's own statement: Reel shares what people
        // make with anyone, which the ESRB's scale puts at Teen.
        "content_rating_details": if app.id == "org.reelstudio.Reel" {
            json!({ "en_US": { "contentRatingSystem": "ESRB", "minimumAge": 13, "minimumAgeText": "Teen" } })
        } else {
            Value::Null
        },
    })
}

/// Delay per tenth of a demo download, so progress is visible. Tests set it to 0.
pub static DOWNLOAD_STEP_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(60);

/// F-Droid as the demo has it: its list of what is new, and the pages of the apps on
/// it. It files nothing under kinds and is not browsed: the demo has no stand-in for
/// F-Droid's category pages, and the made-up catalog's categories stay its own.
pub struct NewOnFDroid(pub crate::source::fdroid::FDroid);

impl crate::source::Source for NewOnFDroid {
    fn kind(&self) -> crate::model::SourceKind {
        self.0.kind()
    }
    fn available_on(&self, platform: &crate::platform::Platform) -> bool {
        self.0.available_on(platform)
    }
    fn search(&self, query: &str, limit: usize) -> Result<Vec<crate::model::AppSummary>> {
        self.0.search(query, limit)
    }
    fn summary(&self, key: &str) -> Result<crate::model::AppSummary> {
        self.0.summary(key)
    }
    fn releases(&self, key: &str) -> Result<Vec<crate::model::Release>> {
        self.0.releases(key)
    }
    fn later_collections(&self, limit: usize) -> Vec<(String, Vec<crate::model::AppSummary>)> {
        self.0.later_collections(limit)
    }
}

/// Made-up games on a made-up Steam: four on sale, one new at its full price, so a
/// sale shows the way a real one does. (id, name, maker, summary, usual and present
/// price in cents, whether there is a Linux build.)
const STEAM_GAMES: &[(u64, &str, &str, &str, u64, u64, bool)] = &[
    (
        4_100_010,
        "Hollow Peaks",
        "Tarn Studio",
        "A quiet climbing game about finding the way back down. (Fictional game.)",
        1999,
        599,
        true,
    ),
    (
        4_100_020,
        "Copper Road",
        "Wren & Ash",
        "Drive a mail van across a country that keeps changing its maps. (Fictional game.)",
        2499,
        1249,
        false,
    ),
    (
        4_100_030,
        "Tidewright",
        "Low Tide Games",
        "Build harbours that the sea is allowed to take back. (Fictional game.)",
        1499,
        974,
        true,
    ),
    (4_100_040, "Small Orchard", "Quince", "Tend twelve trees through forty years. (Fictional game.)", 999, 199, true),
    (
        4_100_050,
        "Kiln and Kettle",
        "Tarn Studio",
        "Run a pottery in a village that wants everything glazed blue. (Fictional game.)",
        2999,
        2999,
        true,
    ),
];

/// A made-up game as Steam's front page lists it.
fn steam_special(game: &(u64, &str, &str, &str, u64, u64, bool)) -> Value {
    let (id, name, _, _, usual, now, linux) = *game;
    json!({ "id": id, "type": 0, "name": name, "discounted": now < usual,
        "discount_percent": ((usual - now) * 100 + usual / 2) / usual, "original_price": usual, "final_price": now,
        "currency": "USD", "windows_available": true, "mac_available": true, "linux_available": linux,
        "header_image": steam_picture(id) })
}

/// The wide picture of a made-up game: drawn like the fictional READMEs' screenshots.
fn steam_picture(id: u64) -> String {
    format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/docs/screenshot-1.png")
}

/// A made-up game's page, as Steam's `appdetails` gives it.
fn steam_details(game: &(u64, &str, &str, &str, u64, u64, bool)) -> Value {
    let (id, name, maker, summary, usual, now, linux) = *game;
    let money = |cents: u64| format!("${}.{:02}", cents / 100, cents % 100);
    json!({ id.to_string(): { "success": true, "data": {
        "name": name, "steam_appid": id, "is_free": false, "short_description": summary,
        "about_the_game": summary, "developers": [maker],
        "platforms": { "windows": true, "mac": true, "linux": linux },
        "price_overview": { "currency": "USD", "final": now, "final_formatted": money(now),
            "initial": usual, "initial_formatted": money(usual), "discount_percent": ((usual - now) * 100 + usual / 2) / usual },
        "release_date": { "coming_soon": false, "date": "3 Oct, 2026" },
        "header_image": steam_picture(id),
        "recommendations": { "total": id % 9_000 + 400 },
        // Steam's screenshots are JPEGs by name; the demo's are drawn as PNGs, which
        // the picture fetcher tells by their first bytes.
        "screenshots": [ { "path_full": format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/docs/screenshot-1.jpg") },
                         { "path_full": format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/docs/screenshot-2.jpg") } ],
        // Every other game has a trailer, as many on Steam do.
        "movies": if (id / 10) % 2 == 1 { json!([ { "name": "Trailer", "thumbnail": format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/docs/screenshot-3.jpg"),
                     "mp4": { "max": format!("https://video.akamai.steamstatic.com/store_trailers/{id}/movie_max.mp4") } } ]) } else { json!([]) },
    } } })
}

pub struct DemoHttp;

/// The fictional GOG account's saves in GOG's cloud, by name: each as it is, and the
/// checksum it is kept under. One cloud for the whole run of a program.
static DEMO_CLOUD: std::sync::Mutex<std::collections::BTreeMap<String, (Vec<u8>, String)>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Where the fictional account's saves of Starfall Tactics are kept in GOG's cloud.
pub const DEMO_SAVES: &str = "https://cloudstorage.gog.com/v1/48628349957132247/51234567890123456";

/// Put a save into the fictional GOG cloud, as another device of the person's would.
pub fn demo_cloud_put(name: &str, bytes: &[u8]) {
    let (_, sum) = crate::gog_saves::pack(bytes);
    DEMO_CLOUD.lock().unwrap().insert(name.to_string(), (bytes.to_vec(), sum));
}

/// What the fictional GOG cloud holds of a save.
pub fn demo_cloud_get(name: &str) -> Option<Vec<u8>> {
    DEMO_CLOUD.lock().unwrap().get(name).map(|(bytes, _)| bytes.clone())
}

/// A torrent client that fetches nothing, for trying the store's own offline: what
/// it is given is half here the first time it is asked, and all here the next.
#[derive(Default)]
pub struct PretendTorrents {
    taken: std::sync::Mutex<Vec<(String, u32)>>,
    /// Whether it was last told to keep sharing (a test reads it).
    pub sharing: std::sync::atomic::AtomicBool,
}

/// Where a pretend download "arrived" and what it brought, by what the store
/// knows the torrent by: for a trial of what happens after a download, with real
/// files a test puts there. Without one, a made-up place is said.
pub fn pretend_arrival(key: &str, place: &str, files: &[(String, u64)]) {
    ARRIVALS.lock().unwrap().insert(key.to_string(), (place.to_string(), files.to_vec()));
}

type Arrival = (String, Vec<(String, u64)>);
static ARRIVALS: std::sync::Mutex<std::collections::BTreeMap<String, Arrival>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

impl crate::torrent::Client for PretendTorrents {
    fn add(&self, key: &str, link: &str) -> Result<()> {
        if link.contains("unreadable") {
            return Err(Error::Unsupported("That torrent file could not be read.".to_string()));
        }
        let mut taken = self.taken.lock().unwrap();
        if !taken.iter().any(|(known, _)| known == key) {
            taken.push((key.to_string(), 0));
        }
        Ok(())
    }

    fn progress(&self, key: &str) -> Option<crate::torrent::Progress> {
        let mut taken = self.taken.lock().unwrap();
        let (_, asked) = taken.iter_mut().find(|(known, _)| known == key)?;
        *asked += 1;
        if let Some((place, files)) = ARRIVALS.lock().unwrap().get(key).cloned() {
            let name = "A torrent".to_string();
            return Some(crate::torrent::Progress {
                done: 1.0,
                finished: true,
                path: place,
                name,
                files,
                // A page's own, or a made-up one for a torrent an app's page offered.
                hash: match key.strip_prefix("torrent:") {
                    // (not shown)
                    Some(hash) => hash.to_string(),
                    None => format!("{:040x}", key.bytes().map(u128::from).sum::<u128>()),
                },
                ..Default::default()
            });
        }
        Some(crate::torrent::Progress {
            done: if *asked > 1 { 1.0 } else { 0.5 },
            finished: *asked > 1,
            path: "/home/you/Downloads/bilby/A torrent".to_string(),
            name: "A torrent".to_string(),
            size: 200 << 20,
            speed: if *asked > 1 { 0 } else { 2 << 20 },
            left: (*asked <= 1).then_some(4000),
            people: Some(if *asked > 1 { 0 } else { 7 }),
            uploaded: if *asked > 1 { 3 << 20 } else { 0 },
            files: vec![("A torrent/setup.exe".to_string(), 150 << 20), ("A torrent/readme.txt".to_string(), 2000)],
            ..Default::default()
        })
    }

    fn forget(&self, key: &str) {
        self.taken.lock().unwrap().retain(|(known, _)| known != key);
    }

    /// As they stand, without moving any of them on.
    fn all(&self) -> Vec<(String, crate::torrent::Progress)> {
        let taken = self.taken.lock().unwrap().clone();
        taken
            .into_iter()
            .map(|(key, asked)| {
                let progress = crate::torrent::Progress {
                    done: if asked > 1 { 1.0 } else { 0.5 },
                    finished: asked > 1,
                    path: "/home/you/Downloads/bilby/A torrent".to_string(),
                    name: "A torrent".to_string(),
                    size: 200 << 20,
                    ..Default::default()
                };
                (key, progress)
            })
            .collect()
    }

    fn share_when_done(&self, share: bool) {
        self.sharing.store(share, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Where the demo's made-up Prowlarr and Jackett answer.
pub const PROWLARR: &str = "http://prowlarr.example:9696";
pub const JACKETT: &str = "http://jackett.example:9117";

/// Where the demo's made-up qBittorrent answers.
pub const QBITTORRENT: &str = "http://qbittorrent.example:8080";

/// Where the demo's made-up "own source" lives, for trying that feature offline.
pub const OWN_SOURCE: &str = "https://workshop.example/apps/index.json";

impl Http for DemoHttp {
    fn get(&self, url: &str) -> Result<String> {
        // How many of everyone who plays the game has each of its achievements.
        if url == format!("{}?gameid=620", crate::achievements::STEAM_GLOBAL_URL) {
            return Ok(json!({ "achievementpercentages": { "achievements": [
                { "name": "FIRST", "percent": "92.4" }, { "name": "TOGETHER", "percent": 4.3 } ] } })
            .to_string());
        }
        // Starfall Tactics' newest build for Windows, and its settings: it keeps
        // saves in GOG's cloud, in a folder of its own.
        if url == "https://content-system.gog.com/products/1207658924/os/windows/builds?generation=2" {
            return Ok(json!({ "items": [{ "link": "https://cdn.gog.com/content-system/v2/meta/demo/starfall" }] })
                .to_string());
        }
        if url.starts_with("https://remote-config.gog.com/components/galaxy_client/clients/51234567890123456?") {
            return Ok(json!({ "content": { "Windows": { "cloudStorage": {
                "enabled": true, "locations": [{ "name": "saves", "location": "<?INSTALL?>/Saves" }] } } } })
            .to_string());
        }
        // The names of what the fictional GOG account owns, as GOG's public listing
        // gives them for several products at once.
        if url == crate::gog_titles::url(&[1207658924, 1495134320]) {
            return Ok(json!([
                { "id": 1207658924u64, "title": "Starfall Tactics", "game_type": "game",
                  "images": { "logo2x": "//images-1.gog-statics.com/demo-starfall.jpg" } },
                { "id": 1495134320u64, "title": "Lanternlight", "game_type": "game", "images": {} },
            ])
            .to_string());
        }
        // The fictional list of run recipes: two that fit Winspect's installer, one
        // that people on Arch say works and one hardly anybody has spoken of.
        if url == crate::runrecipe::SHARED {
            return Ok(json!({ "format": 1,
                "recipes": [
                    { "format": 1, "id": "winspect", "name": "Winspect", "installers": ["WinspectSetup*.exe"],
                      "winetricks": ["corefonts"], "overrides": { "dwrite": "disabled" },
                      "notes": "Its own text drawing is switched off: letters come out blank with it." },
                    { "format": 1, "id": "winspect-ge", "name": "Winspect on GE-Proton", "installers": ["WinspectSetup*.exe"],
                      "proton": "ge" },
                ],
                "records": {
                    "winspect": { "issue": 3, "last": "2026-11-20", "votes": [
                        { "system": "arch", "works": 7, "fails": 1 }, { "system": "fedora", "works": 2, "fails": 0 } ] },
                    "winspect-ge": { "issue": 4, "votes": [ { "system": "debian", "works": 1, "fails": 1 } ] },
                },
            })
            .to_string());
        }
        // A made-up Internet Archive: one thing whose uploader names a licence, and
        // one that names none, which is only given where it was asked for.
        if url.starts_with("https://archive.org/advancedsearch.php") {
            // (Only for one word, so that the demo's other searches are not all
            // joined by the same two results.)
            if !url.contains("almanac") {
                return Ok(json!({ "response": { "numFound": 0, "docs": [] } }).to_string());
            }
            let mut docs = vec![json!({
                "identifier": "harbor-almanac", "title": "Harbor Almanac", "item_size": 7340032,
                "licenseurl": "http://creativecommons.org/licenses/by-sa/4.0/", "publicdate": "2019-03-02T10:00:00Z",
            })];
            if !url.contains("licenseurl%3A") {
                docs.push(json!({ "identifier": "harbor-quest", "title": "Harbor Quest", "item_size": 52428800 }));
            }
            return Ok(json!({ "response": { "numFound": docs.len(), "docs": docs } }).to_string());
        }
        if url == OWN_SOURCE {
            return Ok(json!({
                "name": "Workshop apps",
                "apps": [{
                    "id": "gauge", "name": "Gauge", "summary": "Reads the workshop's sensors.", "author": "The workshop",
                    "releases": [{ "version": "2.1.0", "date": "2026-11-01", "notes": "Faster.", "files": [
                        { "url": "gauge-2.1.0-x86_64.AppImage" },
                        { "url": "gauge-2.1.0-setup-x64.exe" },
                        { "url": "gauge-2.1.0-universal.dmg" },
                        { "url": "gauge_2.1.0_amd64.deb" }
                    ]}]
                }]
            })
            .to_string());
        }
        let not_found = || Error::NotFound(url.to_string());
        if let Some(rest) = url.strip_prefix("https://api.github.com/search/repositories?q=") {
            let q = url_decode(rest.split('&').next().unwrap_or(""));
            let q = q.split(" in:").next().unwrap_or("").to_string();
            let items: Vec<Value> =
                all_apps().filter(|a| matches(&q, &[a.name, a.repo, a.summary])).map(repo_json).collect();
            return Ok(json!({ "total_count": items.len(), "items": items }).to_string());
        }
        if let Some(rest) = url.strip_prefix("https://api.github.com/repos/") {
            let path = rest.split('?').next().unwrap_or("");
            let mut parts = path.split('/');
            let (owner, repo, tail) = (parts.next(), parts.next(), parts.next());
            let app = all_apps().find(|a| Some(a.owner) == owner && Some(a.repo) == repo).ok_or_else(not_found)?;
            return match tail {
                None => Ok(repo_json(app).to_string()),
                Some("releases") => Ok(releases_json(app).to_string()),
                Some("readme") => Ok(json!({
                    "name": "README.md",
                    "download_url": format!("https://raw.githubusercontent.com/{}/{}/main/README.md", app.owner, app.repo),
                })
                .to_string()),
                _ => Err(not_found()),
            };
        }
        if let Some(rest) = url.strip_prefix("https://raw.githubusercontent.com/") {
            let mut parts = rest.split('/');
            let (owner, repo) = (parts.next(), parts.next());
            let app = all_apps().find(|a| Some(a.owner) == owner && Some(a.repo) == repo).ok_or_else(not_found)?;
            return Ok(format!(
                "<p align=\"center\"><img src=\"logo.png\" width=\"120\"></p>\n\n# {name}\n\n[![build](https://example.invalid/badge.svg)](https://example.invalid)\n\n{summary}\n\n![Main window](docs/screenshot-1.png)\n![Another view](docs/screenshot-2.png)\n![A third](docs/screenshot-3.png)\n\n## Features\n\n- Starts in under a second\n- Works offline\n- Keyboard shortcuts for **everything**\n\n## Getting started\n\nInstall {name}, open it, and follow the short tour. See the [handbook](https://example.invalid/docs) for more.\n\n(Fictional project: this is demo data.)\n",
                name = app.name,
                summary = app.summary,
            ));
        }
        if url.starts_with("https://search.f-droid.org/api/search_apps") {
            return Ok(r#"{"apps":[]}"#.to_string());
        }
        // The versions of the two made-up apps on that list.
        if url.starts_with("https://f-droid.org/api/v1/packages/org.example.") {
            return Ok(r#"{"suggestedVersionCode":12,"packages":[{"versionName":"1.2","versionCode":12}]}"#.to_string());
        }
        // F-Droid's list of what changed lately, with two made-up apps added.
        if url == "https://f-droid.org/repo/entry.json" {
            return Ok(r#"{"diffs":{"1796000000000":{"name":"/diff/1796000000000.json","size":4000}}}"#.to_string());
        }
        if url == "https://f-droid.org/repo/diff/1796000000000.json" {
            return Ok(r#"{"packages":{
                "org.example.pebble":{"metadata":{"added":1796100000000,"name":{"en-US":"Pebble Notes"},"summary":{"en-US":"Notes kept on your phone. (Fictional app.)"},"categories":["Writing"]}},
                "org.example.lantern":{"metadata":{"added":1796050000000,"name":{"en-US":"Lantern"},"summary":{"en-US":"A torch with a dimmer. (Fictional app.)"}}}}}"#
                .to_string());
        }
        if let Some(id) = url.strip_prefix("https://flathub.org/api/v2/appstream/") {
            // (Asked in another language, with `?locale=`: the same made-up app. In
            // any language but English its page would not load at all.)
            let id = id.split('?').next().unwrap_or(id);
            return FLATPAKS
                .iter()
                .find(|a| a.id == id)
                .map(|a| flatpak_appstream(a).to_string())
                .ok_or_else(not_found);
        }
        if let Some(rest) = url.strip_prefix("https://flathub.org/api/v2/collection/") {
            // The made-up Flathub files one app by kind, its least installed, as a handy
            // tool; the other kinds have nothing.
            // What is of the same narrow kind as an app, for its page's similar apps.
            if let Some(narrow) = rest.split("subcategories?subcategory=").nth(1).and_then(|r| r.split('&').next()) {
                let hits: Vec<Value> =
                    FLATPAKS.iter().filter(|a| flatpak_kinds(a.id)[1] == narrow).map(flatpak_hit).collect();
                if !hits.is_empty() {
                    return Ok(json!({ "hits": hits, "totalHits": hits.len() }).to_string());
                }
            }
            if rest.starts_with("category/") {
                let tool = FLATPAKS.iter().min_by_key(|a| a.installs).filter(|_| rest.starts_with("category/Utility"));
                let hits: Vec<Value> = tool.into_iter().map(flatpak_hit).collect();
                return Ok(json!({ "hits": hits, "totalHits": hits.len() }).to_string());
            }
            // Popular: most installed first. The other lists: the same apps, turned round.
            let mut apps: Vec<&DemoFlatpak> = FLATPAKS.iter().collect();
            apps.sort_by_key(|a| std::cmp::Reverse(a.installs));
            if !rest.starts_with("popular") {
                apps.reverse();
            }
            let hits: Vec<Value> = apps.into_iter().map(flatpak_hit).collect();
            return Ok(json!({ "hits": hits, "totalHits": hits.len() }).to_string());
        }
        if let Some(id) = url.strip_prefix("https://flathub.org/api/v2/stats/") {
            let app = FLATPAKS.iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound(url.to_string()))?;
            return Ok(json!({ "installs_total": app.installs * 31, "installs_last_month": app.installs }).to_string());
        }
        if let Some(id) = url.strip_prefix("https://flathub.org/api/v2/summary/") {
            let app = FLATPAKS.iter().find(|a| a.id == id).ok_or_else(not_found)?;
            return Ok(
                json!({ "arches": ["x86_64", "aarch64"], "download_size": app.size, "installed_size": app.size * 3 })
                    .to_string(),
            );
        }
        if let Some(rest) = url.strip_prefix("https://codeberg.org/api/v1/repos/search?q=") {
            let q = url_decode(rest.split('&').next().unwrap_or(""));
            let data: Vec<Value> =
                CODEBERG.iter().filter(|a| matches(&q, &[a.name, a.repo, a.summary])).map(forgejo_repo_json).collect();
            return Ok(json!({ "ok": true, "data": data }).to_string());
        }
        if let Some(rest) = url.strip_prefix("https://codeberg.org/api/v1/repos/") {
            let path = rest.split('?').next().unwrap_or("");
            let mut parts = path.split('/');
            let (owner, repo, tail) = (parts.next(), parts.next(), parts.next());
            let app = CODEBERG.iter().find(|a| Some(a.owner) == owner && Some(a.repo) == repo).ok_or_else(not_found)?;
            return match tail {
                None => Ok(forgejo_repo_json(app).to_string()),
                Some("releases") => Ok(forgejo_releases_json(app).to_string()),
                _ => Err(not_found()),
            };
        }
        if let Some(rest) = url.strip_prefix("https://aur.archlinux.org/rpc/v5/search/") {
            let q = url_decode(rest.split('?').next().unwrap_or(""));
            let results: Vec<Value> = AUR.iter().filter(|p| matches(&q, &[p.name, p.summary])).map(aur_json).collect();
            return Ok(
                json!({ "resultcount": results.len(), "results": results, "type": "search", "version": 5 }).to_string()
            );
        }
        if let Some(name) = url.strip_prefix("https://aur.archlinux.org/rpc/v5/info?arg[]=") {
            let name = url_decode(name);
            let results: Vec<Value> = AUR.iter().filter(|p| p.name == name).map(aur_json).collect();
            return Ok(json!({ "resultcount": results.len(), "results": results, "type": "multiinfo", "version": 5 })
                .to_string());
        }
        // A made-up Steam's front page, and its games' pages.
        if url.starts_with("https://store.steampowered.com/api/featuredcategories?") {
            let (sale, new): (Vec<_>, Vec<_>) = STEAM_GAMES.iter().partition(|game| game.5 < game.4);
            let list = |games: Vec<&(u64, &str, &str, &str, u64, u64, bool)>| -> Vec<Value> {
                games.into_iter().map(steam_special).collect()
            };
            return Ok(
                json!({ "specials": { "items": list(sale) }, "new_releases": { "items": list(new) } }).to_string()
            );
        }
        if let Some(rest) = url.strip_prefix("https://store.steampowered.com/api/storesearch/?term=") {
            let q = url_decode(rest.split('&').next().unwrap_or(""));
            let items: Vec<Value> = STEAM_GAMES
                .iter()
                .filter(|game| matches(&q, &[game.1, game.3]))
                .map(|&(id, name, _, _, usual, now, linux)| {
                    json!({ "type": "app", "name": name, "id": id,
                        "price": { "currency": "USD", "initial": usual, "final": now },
                        "platforms": { "windows": true, "mac": true, "linux": linux },
                        "tiny_image": steam_picture(id) })
                })
                .collect();
            return Ok(json!({ "total": items.len(), "items": items }).to_string());
        }
        // What the makers of one made-up game posted for its players.
        if url.contains("/ISteamNews/GetNewsForApp/v2/?appid=4100010&") {
            return Ok(json!({ "appnews": { "appid": 4_100_010, "newsitems": [{
                "gid": "1", "title": "The winter routes are open", "author": "Tarn Studio",
                "contents": "Four new climbs above the snow line, and a photo mode for the way down. (Fictional news.)",
                "date": 1_796_000_000i64,
            }] } })
            .to_string());
        }
        if let Some(rest) = url.strip_prefix("https://store.steampowered.com/api/appdetails?appids=") {
            let key = rest.split('&').next().unwrap_or("");
            if let Some(game) = STEAM_GAMES.iter().find(|game| game.0.to_string() == key) {
                return Ok(steam_details(game).to_string());
            }
        }
        Err(not_found())
    }

    /// A made-up qBittorrent at [`QBITTORRENT`], for trying that feature offline: it
    /// lets anyone in but "nobody", takes every torrent and has each half fetched,
    /// and its one plugin finds one torrent for any search.
    fn talk(&self, url: &str, form: &str, _cookie: &str) -> Result<(String, Option<String>)> {
        let Some(what) = url.strip_prefix(QBITTORRENT).and_then(|rest| rest.strip_prefix("/api/v2/")) else {
            return Err(Error::NotFound(url.to_string()));
        };
        static TAKEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let said = match what {
            "auth/login" if form.contains("username=nobody") => {
                return Err(Error::Status { code: 401, url: url.to_string() })
            }
            "auth/login" => return Ok((String::new(), Some("QBT_SID_8080=demo".to_string()))),
            "app/version" => "v5.3.0".to_string(),
            "torrents/add" => {
                TAKEN.lock().unwrap().push(form.to_lowercase());
                "Ok.".to_string()
            }
            "torrents/info" => {
                let hash = form.trim_start_matches("hashes=").to_lowercase();
                match TAKEN.lock().unwrap().iter().any(|link| link.contains(&hash)) {
                    true => json!([{ "name": "A torrent", "progress": 0.5, "state": "downloading", "content_path": "/home/you/Downloads/A torrent",
                        "size": 104857600, "dlspeed": 1048576, "eta": 50, "num_seeds": 5, "num_leechs": 2, "uploaded": 0 }])
                        .to_string(),
                    false => "[]".to_string(),
                }
            }
            "search/start" => json!({ "id": 1 }).to_string(),
            "search/results" => json!({ "status": "Stopped", "total": 1, "results": [{
                "fileName": "Harbor Charts 2", "fileUrl": "magnet:?xt=urn:btih:00000000000000000000000000000000000000dd",
                "fileSize": 52428800, "nbSeeders": 31, "nbLeechers": 2, "siteUrl": "https://www.charts.example",
                "descrLink": "https://www.charts.example/2", "pubDate": 1700000000, "engineName": "charts",
            }]})
            .to_string(),
            _ => String::new(),
        };
        Ok((said, None))
    }

    fn post_form(&self, url: &str, _body: &str) -> Result<String> {
        // Signing in to the fictional GitHub: a code, and a yes the first time it is asked.
        if url == crate::github_login::CODE_URL {
            return Ok(json!({
                "device_code": "demo-device-code", "user_code": "DEMO-1234",
                "verification_uri": "https://github.com/login/device", "expires_in": 900, "interval": 0,
            })
            .to_string());
        }
        if url == crate::github_login::TOKEN_URL {
            return Ok(json!({ "access_token": "demo-token", "token_type": "bearer", "scope": "" }).to_string());
        }
        // Signing in to the fictional Steam with a code: a code, a fresh one the first
        // time it is asked about, and a yes the second.
        if url == crate::steam_qr::BEGIN_URL {
            return Ok(json!({ "response": {
                "client_id": "1001", "request_id": "ZGVtbw==", "interval": 0,
                "challenge_url": "https://s.team/q/1/1001",
            }})
            .to_string());
        }
        if url == crate::steam_qr::POLL_URL {
            if _body.contains("client_id=1001") {
                return Ok(json!({ "response": {
                    "had_remote_interaction": true, "new_client_id": "1002", "new_challenge_url": "https://s.team/q/1/1002",
                }})
                .to_string());
            }
            // {"sub":"76561198000000001"} between two dots, as Steam's keys carry the account number.
            return Ok(json!({ "response": {
                "refresh_token": "demo.refresh.token",
                "access_token": "demo.eyJzdWIiOiI3NjU2MTE5ODAwMDAwMDAwMSJ9.signature",
                "account_name": "demo",
            }})
            .to_string());
        }
        Err(Error::NotFound(url.to_string()))
    }

    fn post_signed(&self, url: &str, authorization: &str, _body: &str) -> Result<String> {
        // (Where the repositories were, as before they moved: see `moved`.)
        if url.contains("/repos/OnCrumpet/") {
            return Err(Error::NotFound(url.to_string()));
        }
        // The fictional GitHub files a report for whoever signed in to it.
        if url == crate::report::ISSUES && authorization == "Bearer demo-token" {
            return Ok(json!({ "number": 7, "html_url": "https://github.com/AndrewGBest/Bilby/issues/7" }).to_string());
        }
        // And takes a word on a run recipe from them.
        if url.starts_with(crate::report::RECIPE_ISSUES)
            && url.ends_with("/comments")
            && authorization == "Bearer demo-token"
        {
            return Ok(json!({ "id": 31 }).to_string());
        }
        Err(Error::Status { code: 401, url: url.to_string() })
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        // What the fictional GOG account owns, told to whoever shows its key.
        if url == crate::gog_account::OWNED_URL && authorization == "Bearer demo-gog-key" {
            return Ok(json!({ "owned": [1207658924u64, 1495134320u64] }).to_string());
        }
        // Its achievements in Starfall Tactics, to the key for that game.
        if url == format!("{}?locale=en-US", crate::achievements::gog_url("51234567890123456", "48628349957132247"))
            && authorization == "Bearer demo-saves-key"
        {
            return Ok(json!({ "total_count": 2, "items": [
                { "achievement_key": "win", "visible": true, "name": "First Victory", "description": "Win a battle",
                  "date_unlocked": "2026-11-30T18:00:00+0000", "rarity": 61.0 },
                { "achievement_key": "fleet", "visible": true, "name": "Admiral", "description": "Command a fleet of ten",
                  "date_unlocked": null, "rarity": 8.5 },
            ] })
            .to_string());
        }
        // Its saves of Starfall Tactics in GOG's cloud, to the key for that game.
        if url == DEMO_SAVES && authorization == "Bearer demo-saves-key" {
            let cloud = DEMO_CLOUD.lock().unwrap();
            if cloud.is_empty() {
                return Err(Error::Status { code: 404, url: url.to_string() });
            }
            let entries: Vec<Value> =
                cloud.iter().map(|(name, (_, hash))| json!({ "name": name, "hash": hash })).collect();
            return Ok(Value::Array(entries).to_string());
        }
        // How long the fictional account has played one of its games, as GOG has it.
        if url.starts_with("https://gameplay.gog.com/games/1207658924/users/")
            && url.ends_with("/sessions")
            && authorization == "Bearer demo-gog-key"
        {
            return Ok(json!({ "time_sum": 125 }).to_string());
        }
        Err(Error::NotFound("that address".to_string()))
    }

    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        _wanted: &[&str],
        _most: u64,
    ) -> Result<crate::http::Fetched> {
        let name = url.strip_prefix(&format!("{DEMO_SAVES}/")).filter(|_| authorization == "Bearer demo-saves-key");
        match name.and_then(|name| DEMO_CLOUD.lock().unwrap().get(&name.replace("%20", " ")).cloned()) {
            Some((bytes, _)) => Ok((bytes, Vec::new())),
            None => Err(Error::Status { code: 404, url: url.to_string() }),
        }
    }

    fn put_signed(&self, url: &str, authorization: &str, _headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        use std::io::Read;
        let name = url.strip_prefix(&format!("{DEMO_SAVES}/")).filter(|_| authorization == "Bearer demo-saves-key");
        let Some(name) = name else { return Err(Error::Status { code: 403, url: url.to_string() }) };
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(body).read_to_end(&mut bytes)?;
        demo_cloud_put(&name.replace("%20", " "), &bytes);
        Ok(())
    }

    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        // The fictional ratings service takes one review of an app from each person,
        // as the real one does. Nothing is kept: it goes by what the review says.
        if url == crate::reviewing::ODRS_SUBMIT {
            let again = serde_json::from_str::<Value>(body)
                .ok()
                .is_some_and(|v| v["summary"].as_str().is_some_and(|title| title.eq_ignore_ascii_case("again")));
            return Ok(match again {
                true => json!({ "success": false, "msg": "already reviewed this app" }),
                false => json!({ "success": true, "msg": "added" }),
            }
            .to_string());
        }
        Err(Error::NotFound("that address".to_string()))
    }

    fn get_private(&self, url: &str) -> Result<String> {
        // Which of a game's achievements the fictional Steam account has, asked with its
        // own key, and which of them are hidden until earned.
        if url.starts_with(crate::achievements::STEAM_PLAYER_URL)
            && url.contains("key=0123456789ABCDEF0123456789ABCDEF&steamid=76561198000000001&appid=620&")
        {
            return Ok(json!({ "playerstats": { "success": true, "achievements": [
                { "apiname": "FIRST", "achieved": 1, "unlocktime": 1_700_000_000u64,
                  "name": "First Steps", "description": "Finish the first chamber" },
                { "apiname": "TOGETHER", "achieved": 0, "unlocktime": 0,
                  "name": "Better Together", "description": "Finish a chamber with a friend" },
                { "apiname": "ENDING", "achieved": 0, "unlocktime": 0, "name": "The End", "description": "" },
            ] } })
            .to_string());
        }
        if url.starts_with(crate::achievements::STEAM_SCHEMA_URL) && url.contains("appid=620&") {
            return Ok(json!({ "game": { "availableGameStats": { "achievements": [
                { "name": "ENDING", "hidden": 1 } ] } } })
            .to_string());
        }
        // The key for Starfall Tactics' saves, asked for with the fictional account's
        // lasting key, as GOG gives it.
        if url.starts_with("https://auth.gog.com/token?client_id=51234567890123456&client_secret=demosecret")
            && url.contains("refresh_token=demo-gog-lasting-key")
            && url.contains("without_new_session=1")
        {
            return Ok(json!({ "access_token": "demo-saves-key", "user_id": "48628349957132247" }).to_string());
        }
        // A made-up Prowlarr and a made-up Jackett, for trying those offline: each
        // takes any key but "wrong", and finds one torrent for any search.
        if url.starts_with(PROWLARR) || url.starts_with(JACKETT) {
            if url.contains("apikey=wrong") {
                return Err(Error::Status { code: 401, url: "that address".to_string() });
            }
            let path = url.split('?').next().unwrap_or("");
            return match path.strip_prefix(PROWLARR).or_else(|| path.strip_prefix(JACKETT)).unwrap_or("") {
                "/api/v1/system/status" if url.starts_with(PROWLARR) => {
                    Ok(json!({ "appName": "Prowlarr", "version": "1.30.2" }).to_string())
                }
                "/api/v1/search" if url.starts_with(PROWLARR) => Ok(json!([{
                    "title": "Harbor Atlas 3", "size": 314572800, "seeders": 58, "leechers": 6, "protocol": "torrent",
                    "magnetUrl": "magnet:?xt=urn:btih:00000000000000000000000000000000000000ee&dn=Harbor%20Atlas%203",
                    "infoUrl": "https://atlas.example/3", "indexer": "Atlas Example", "publishDate": "2026-10-02T08:00:00Z",
                }])
                .to_string()),
                "/api/v2.0/indexers/all/results/torznab/api" if url.starts_with(JACKETT) && url.contains("t=caps") => {
                    Ok("<caps><server title=\"Jackett\"/></caps>".to_string())
                }
                "/api/v2.0/indexers/all/results/torznab/api" if url.starts_with(JACKETT) => Ok(concat!(
                    "<rss><channel><item><title>Harbor Pilot 9</title>",
                    "<jackettindexer id=\"pilot\">Pilot Example</jackettindexer>",
                    "<comments>https://pilot.example/9</comments><size>20971520</size>",
                    "<torznab:attr name=\"seeders\" value=\"14\" /><torznab:attr name=\"peers\" value=\"15\" />",
                    "<torznab:attr name=\"infohash\" value=\"00000000000000000000000000000000000000ff\" />",
                    "</item></channel></rss>"
                )
                .to_string()),
                _ => Err(Error::NotFound("that address".to_string())),
            };
        }
        // Signing in to the fictional GOG: its one-time code is swapped for a key.
        if url.starts_with(crate::gog_account::TOKEN_URL) && url.contains("code=one-time-code-1") {
            return Ok(json!({
                "access_token": "demo-gog-key",
                // The key that lasts, as GOG gives one with every sign-in.
                "refresh_token": "demo-gog-lasting-key",
                "user_id": "48628349957132247",
            })
            .to_string());
        }
        // And its lasting key for a working one, later on.
        if url.starts_with(crate::gog_account::TOKEN_URL)
            && url.contains("grant_type=refresh_token")
            && url.contains("refresh_token=demo-gog-lasting-key")
        {
            return Ok(json!({ "access_token": "demo-gog-key", "refresh_token": "demo-gog-lasting-key" }).to_string());
        }
        // What the fictional Steam account owns, asked with its own Web API key: one
        // game more, and how long it was played.
        if url.starts_with(crate::steam_qr::OWNED_URL)
            && url.contains("key=0123456789ABCDEF0123456789ABCDEF&")
            && url.contains("steamid=76561198000000001")
        {
            return Ok(json!({ "response": { "game_count": 4, "games": [
                { "appid": 620 }, { "appid": 440 }, { "appid": 10 },
                { "appid": 732, "playtime_forever": 45, "rtime_last_played": 1_700_000_000u64 },
            ] } })
            .to_string());
        }
        if url.starts_with(crate::steam_qr::OWNED_URL) && url.contains("steamid=76561198000000001") {
            return Ok(json!({ "response": { "game_count": 2, "games": [
                    { "appid": 620, "playtime_forever": 754, "rtime_last_played": 1_700_000_000u64 },
                    { "appid": 440 },
                ] } })
            .to_string());
        }
        Err(Error::NotFound("that address".to_string()))
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        if url.starts_with("https://flathub.org/api/v2/search") {
            let query = serde_json::from_str::<Value>(body)
                .ok()
                .and_then(|v| v["query"].as_str().map(str::to_string))
                .unwrap_or_default();
            let hits: Vec<Value> =
                FLATPAKS.iter().filter(|a| matches(&query, &[a.name, a.summary, a.id])).map(flatpak_hit).collect();
            return Ok(json!({ "hits": hits, "query": query, "totalHits": hits.len() }).to_string());
        }
        if url == crate::ratings::ODRS_FETCH {
            let asked = serde_json::from_str::<Value>(body)
                .ok()
                .and_then(|v| v["app_id"].as_str().map(str::to_string))
                .unwrap_or_default();
            let Some(app) = FLATPAKS.iter().find(|a| a.id == asked) else { return Ok("[]".to_string()) };
            // Its reviews are in English, and the service keeps to the language asked
            // for: asked for another, it has none.
            let in_english =
                serde_json::from_str::<Value>(body).is_ok_and(|v| v["locale"].as_str().unwrap_or("en") == "en");
            if !in_english {
                return Ok("[]".to_string());
            }
            let review = |rating: u32, who: &str, days_before: u64, title: &str, text: String| {
                json!({
                    "app_id": app.id, "rating": rating, "summary": title, "description": text, "user_display": who,
                    "date_created": app.date_unix - days_before * 86_400, "version": app.version, "distro": "Demo Linux",
                    "karma_up": 4, "karma_down": 0, "score": rating, "locale": "en",
                })
            };
            return Ok(json!([
                review(100, "Marta", 3, "Exactly what I wanted", format!("{} opens fast and stays out of the way. I moved everything over in an evening.", app.name)),
                review(80, "J. Okafor", 21, "Good, with one wish", "Does what it says. I would like bigger text in the lists, but it has been reliable for months.".to_string()),
                review(40, "sam", 60, "Lost my window layout", "After the last update it forgot how I had things arranged. Everything else still works. (Fictional review: this is demo data.)".to_string()),
            ])
            .to_string());
        }
        Err(Error::NotFound(url.to_string()))
    }

    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        // Starfall Tactics' build's description, packed as GOG packs it.
        if url == "https://cdn.gog.com/content-system/v2/meta/demo/starfall" {
            use std::io::Write;
            let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            packer.write_all(br#"{"clientId":"51234567890123456","clientSecret":"demosecret"}"#)?;
            std::fs::write(dest, packer.finish()?)?;
            return Ok(String::new());
        }
        // Star ratings, in the shape the ratings service publishes them.
        if url == crate::ratings::ODRS_RATINGS {
            let all: serde_json::Map<String, Value> = FLATPAKS
                .iter()
                .map(|a| {
                    let [one, two, three, four, five] = a.stars;
                    let total = one + two + three + four + five;
                    (a.id.to_string(), json!({ "star0": 0, "star1": one, "star2": two, "star3": three, "star4": four, "star5": five, "total": total }))
                })
                .collect();
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bytes = Value::Object(all).to_string().into_bytes();
            progress(bytes.len() as u64, Some(bytes.len() as u64));
            std::fs::write(dest, &bytes)?;
            return Ok(hex(&Sha256::digest(&bytes)));
        }
        // A build script from the AUR: an archive with nothing in it, which is all
        // a made-up machine's `tar` needs.
        if url.contains("/cgit/aur.git/snapshot/") {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(dest, b"")?;
            return Ok(hex(&Sha256::digest(b"")));
        }
        // Icons: Flathub's, and the logo a fictional project's README shows.
        if url.ends_with("/icon.png") || url.ends_with("/logo.png") {
            let seed = url.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bytes = mock_icon(seed);
            progress(bytes.len() as u64, Some(bytes.len() as u64));
            std::fs::write(dest, &bytes)?;
            return Ok(hex(&Sha256::digest(&bytes)));
        }
        // The fictional owners have no pictures.
        if url.ends_with(".png?size=460") {
            return Err(Error::NotFound(url.to_string()));
        }
        // Their READMEs do show the app: a drawn stand-in for a screenshot.
        if let Some(at) = url.find("/docs/screenshot-") {
            let variant = url[at..].bytes().filter(u8::is_ascii_digit).map(|d| (d - b'0') as usize).next().unwrap_or(1);
            let seed = url.bytes().take(at).fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bytes = mock_screenshot(seed, variant);
            progress(bytes.len() as u64, Some(bytes.len() as u64));
            std::fs::write(dest, &bytes)?;
            return Ok(hex(&Sha256::digest(&bytes)));
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let payload = payload_of(url);
        let total = payload.len() as u64;
        for step in 1..=10u64 {
            std::thread::sleep(std::time::Duration::from_millis(
                DOWNLOAD_STEP_MS.load(std::sync::atomic::Ordering::Relaxed),
            ));
            if !progress(total * step / 10, Some(total)) {
                return Err(Error::Cancelled);
            }
        }
        std::fs::write(dest, payload)?;
        Ok(hex(&Sha256::digest(payload)))
    }
}

/// Fictional repositories for the system's package manager: a CachyOS-style layout for
/// pacman and an Ubuntu-style one for apt. Each catalog only uses the one its platform has.
pub fn system_repos() -> Vec<crate::source::system::Backend> {
    use crate::model::SourceKind;
    use crate::source::system::{Backend, SystemPackage};
    let package = |name: &str, version: &str, summary: &str, repo: &str, arch: &str| SystemPackage {
        name: name.to_string(),
        version: version.to_string(),
        summary: summary.to_string(),
        repo: repo.to_string(),
        arch: arch.to_string(),
        homepage: format!("https://example.invalid/{name}"),
        license: "GPL-3.0-or-later".to_string(),
        size: 18 * 1024 * 1024,
        installed: 64 * 1024 * 1024,
        built: "2026-11-08".to_string(),
    };
    vec![
        Backend::Fixed {
            kind: SourceKind::Pacman,
            packages: vec![
                package(
                    "swiftkernel",
                    "6.17.4-2",
                    "Linux kernel tuned for desktop responsiveness.",
                    "cachyos-v3",
                    "x86_64_v3",
                ),
                package("pinecone", "0.61.0-1.1", "Fast fuzzy finder for the terminal.", "cachyos-v3", "x86_64_v3"),
                package("harbor", "5.3.1-1", "Run and manage containers without a daemon.", "extra", "x86_64"),
                // Also on GitHub in this catalog: one app, two sources.
                package("relay", "2.1.0-1", "Send files between nearby devices without the cloud.", "extra", "x86_64"),
                package("mistral-fonts", "4.1-1", "A family of clear interface typefaces.", "extra", "any"),
                // What AppImages need to start, for a system that lacks it.
                package("fuse2", "2.9.9-5", "Lets programs mount their own file systems.", "extra", "x86_64"),
                package("coreshell", "5.3-1", "The standard command interpreter.", "core", "x86_64"),
            ],
            // One current, one with a newer version waiting in the repository.
            installed: vec![("coreshell".into(), "5.3-1".into()), ("harbor".into(), "5.2.0-1".into())],
        },
        Backend::Fixed {
            kind: SourceKind::Apt,
            packages: vec![
                package(
                    "harbor",
                    "5.0.3+ds1-2ubuntu1",
                    "Run and manage containers without a daemon.",
                    "noble-updates/universe",
                    "amd64",
                ),
                package("pinecone", "0.44.1-1", "Fast fuzzy finder for the terminal.", "noble/universe", "amd64"),
                package("fonts-mistral", "4.1-1", "A family of clear interface typefaces.", "noble/main", "all"),
            ],
            installed: vec![("harbor".into(), "5.0.3+ds1-2ubuntu1".into())],
        },
    ]
}

/// Discover-page index for the demo catalog.
pub fn index() -> Index {
    let mut apps: Vec<IndexEntry> = APPS
        .iter()
        .map(|a| IndexEntry {
            id: format!("github:{}/{}", a.owner, a.repo),
            name: a.name.to_string(),
            author: a.owner.to_string(),
            summary: a.summary.to_string(),
            category: a.category.to_string(),
            os: a.os.iter().map(|s| s.to_string()).collect(),
            tv: a.tv,
            tv_only: false,
            // Files of the recent releases, as an index generator would record them.
            files: a.releases.iter().flat_map(|(_, _, files)| files.iter()).map(|f| f.to_string()).collect(),
        })
        .collect();
    apps.extend(AUR.iter().map(|p| IndexEntry {
        id: format!("aur:{}", p.name),
        name: p.name.to_string(),
        author: p.maintainer.to_string(),
        summary: p.summary.to_string(),
        category: "Arch User Repository".to_string(),
        os: vec!["arch".to_string()],
        tv: false,
        tv_only: false,
        files: vec![],
    }));
    Index { apps }
}
