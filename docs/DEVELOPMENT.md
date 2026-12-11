# Building, running and working on Crumpet Store

For what Crumpet Store is, start with the [README](../README.md). For why it is built the way
it is, see the [design notes](DESIGN.md).

## What you need

- Rust, from [rustup](https://rustup.rs).
- On Linux, to build: a C toolchain, `pkg-config`, and the development files for
  fontconfig and xkbcommon. On Debian or Ubuntu:

  ```sh
  sudo apt install build-essential pkg-config libfontconfig1-dev libxkbcommon-dev libwebkit2gtk-4.1-dev libgtk-3-dev libasound2-dev libudev-dev
  ```

- On Linux, to run: `libxkbcommon` (and `libxkbcommon-x11` on X11).

## Run it

```sh
# The store, against the real sources
cargo run --release -p crumpet-store

# The store, with the offline demo catalog (made-up apps, nothing is installed)
cargo run -p crumpet-store -- --demo
```

### Try it as another device

`--as <platform>` makes Crumpet Store behave as another device, which is the quickest way to
see what a phone, a TV or a Windows-on-Arm laptop would be offered.
`crumpet-fetch --list-platforms` lists the choices.

```sh
cargo run -p crumpet-store -- --demo --as android-tv --ui tv
cargo run -p crumpet-store -- --demo --as windows-arm64
cargo run -p crumpet-store -- --demo --as android-arm64 --ui mobile --size 412x892
```

A demo or an `--as` run never looks at or changes the real system: the device page and
system updates use a made-up machine.

### From a terminal

```sh
crumpet-fetch device                 # what was detected about this machine
crumpet-fetch search ripgrep         # search the real sources
crumpet-fetch show github:sharkdp/fd # the files this machine can install
crumpet-fetch classify ripgrep-14.1.0-x86_64-unknown-linux-musl.tar.gz
crumpet-fetch doctor                 # check that the sources answer as expected
```

`crumpet-fetch` is Crumpet Fetch's command. It is not built here: it comes with
[Fetch's releases](https://github.com/OnCrumpet/Crumpet-Fetch/releases), or from a
checkout of [its repository](https://github.com/OnCrumpet/Crumpet-Fetch)
(`cargo run -p crumpet-fetch-cli -- ...` there).

Add `--demo` to any of them to use the demo catalog instead of the network.

### Keys

| Layout | Keys |
|---|---|
| Desktop | `Ctrl+K` or `/` starts a search. `Esc` or `Alt+Left` goes back |
| Phone | A window narrower than 700 px becomes the phone layout |
| TV | Arrow keys, Enter and Escape, which is what a remote sends |

### Settings from the environment

- `GITHUB_TOKEN` (or a token saved in Settings) raises GitHub's limit from 60 to 5,000
  requests an hour.
- `HTTPS_PROXY` / `ALL_PROXY` are honoured (untested behind a real proxy).

## Test it

```sh
cargo test --workspace
```

The tests need no internet. Network tests start their own local server, and interface
tests drive the real window without a display. On Linux, a handful more run the
finished program under `xvfb-run` and are skipped if it is not installed. CI runs
everything on Linux, Windows and macOS, and builds the Android app. More in [Testing](DESIGN.md#8-testing).

Nothing in this repository asks the real stores. The tests that do (one search per
store) are Crumpet Fetch's: its `crates/fetch/tests/live.rs` and
`crates/install/tests/live.rs`, which its own daily workflow runs
(`.github/workflows/canary.yml` there; a failure opens an issue there) and which are
run by hand in a checkout of Fetch:

```sh
cargo test -p crumpet-fetch --test live -- --ignored
```

Before committing, run what CI runs:

```sh
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
python3 scripts/i18n.py --check && python3 scripts/changelog.py --check
scripts/screen-reader.sh
```

The last is not part of `cargo test`: on Linux it runs the built program
(`target/debug/crumpet-store`, or the one `CRUMPET_STORE=path` names) and asks for its
buttons as a screen reader would.

[CONTRIBUTING.md](../CONTRIBUTING.md) says how changes are reviewed and how the code
is written.

## Drive it with a script

The app can be driven by a script, which is how the screenshots are made:

```sh
cargo run -p crumpet-store -- --demo --as android-tv --ui tv --size 1920x1080 \
    --script "down right ok" --screenshot tv.png --report tv.txt
```

- `--script` replays keys (`up down left right ok back tab`), `click:X,Y`, `wheel:X,Y`, `text:WORD`,
  `install:N`, `section:N` (a section of Settings, by its place among the chips) and `wait`,
  one step every quarter second.
- `--report` writes what ended up on screen as `key=value` lines.
- `--page discover|search|library|settings|system` and `--open <app id>` start
  somewhere other than the home page.
- Without a display, run it under `xvfb-run` with `SLINT_BACKEND=winit-software`.
  `scripts/try.sh out.png --demo ...` does that with a throw-away home, so nothing of
  your own is touched, and writes the report beside the picture. It runs
  `target/debug/crumpet-store`, or the build `CRUMPET_STORE=path` names.

In the demo catalog the made-up authors have no pictures, so tiles show initials until
an app's page has been opened once and its logo cached.

## Release it

Releases are built by the `Release` workflow, and made by the maintainer with the
`/release` skill (`.claude/skills/release/SKILL.md`), which has every step. In short:

1. **Crumpet Fetch first.** A release is built from a tag of Fetch, never from a
   branch. If the store needs anything of Fetch's that is not in a tag yet, tag and
   release Fetch (pushing a `v…` tag there does it), then name that tag for each of
   Fetch's crates under `[workspace.dependencies]` in the root `Cargo.toml` and run
   `cargo update` for them so `Cargo.lock` follows.
2. **Changelog.** `python3 scripts/changelog.py --release X.Y.Z` joins the files in
   [changelog.d](../changelog.d/README.md) into [CHANGELOG.md](../CHANGELOG.md) under
   a heading for the new version, with today's date, and removes them. Nobody writes
   under "Unreleased" by hand. That section becomes the release's notes.
3. Change `version` in `Cargo.toml`, run `cargo update --workspace --offline` so
   `Cargo.lock` follows, and commit both.
4. Push, and wait for CI to pass.
5. Start the workflow from the Actions page (or `gh workflow run release.yml -f
   version=vX.Y.Z`). It checks that the version matches `Cargo.toml`, builds each
   system's files, creates the tag and publishes the release with a `SHA256SUMS` file
   and a signed record of where the files were built. The `crumpet-fetch` command is
   not among them: it is in Fetch's releases.

Published releases and their tags cannot be changed afterwards. A release that went
wrong is followed by a new one.

## Where the code is

This repository is the window. What it shows is decided by Crumpet Fetch, the engine,
which is a repository of its own, taken here at a tag (the root `Cargo.toml` names it,
and says how to point Cargo at a copy beside this one to work on both).

```
crates/app      crumpet-store, the window
  ui/types.slint                `Store`: everything the layouts show and can ask for
  ui/desktop.slint, mobile.slint, tv.slint    the three layouts
  ui/widgets.slint, lists.slint, details.slint, library.slint, settings.slint,
  ui/settings-page.slint, overlays.slint      what the desktop and phone layouts share
  ui/theme.slint                colours, sizes of text and corners
  src/lib.rs                    `App`, the controller, and what it holds while running
  src/wiring.rs                 connects each callback of `Store` to a method of `App`
  src/state.rs                  the store's own settings (store/settings.json), with
                                Fetch's shared library beside them as one value
  src/options.rs, script.rs     the command line; driving the app without a person
  src/search.rs, details.rs, installing.rs, library.rs, updates.rs, settings.rs,
  src/accounts.rs, reviews.rs, torrents.rs, activity.rs, ...
                                what `App` does, one file per part of the store
  src/provenance.rs             was an update of the store built by its own workflow?
  src/translate.rs, translating.rs    translating a review on the device
  src/video.rs, hls.rs, sound.rs, gamepad.rs, tray.rs, keyboard.rs, osk.rs
                                trailers, sounds, a controller, the tray, the TV's keyboard
  src/android.rs                what only Android can do, through its Java side (android/)
  i18n/                         the translations (see CONTRIBUTING.md)
  tests/                        the interface tests (ui/), and parity.rs: every layout
                                can do what the others can
crates/signin   crumpet-store-signin: Fetch's sign-in window built as a program of its
                own (`crumpet-fetch-signin`), which the store runs on Linux
packaging/                    icons, the Linux menu entry and AppImage script, the macOS bundle
changelog.d/                  one file per change waiting for the next release
site/                         the one page kept on the web (see site/README.md)
scripts/i18n.py               gathers the interface's text for translating
scripts/changelog.py          checks changelog.d, and joins it into CHANGELOG.md at a release
scripts/try.sh                runs the real app without a display and takes a picture
scripts/screen-reader.sh      checks that a screen reader (AT-SPI, as Orca uses) finds the app's buttons
scripts/cjk-font.py           remakes the cut-down Chinese, Japanese and Korean font Crumpet Store carries
scripts/notices.py            lists the licences of everything the program is built from
scripts/android-dex.sh        rebuilds the small Java part of the Android app

Crumpet Fetch   github.com/OnCrumpet/Crumpet-Fetch: everything the store knows and
                decides, with no interface. Three crates the store builds in:
  crates/fetch      crumpet-fetch: finding
    src/platform.rs               what this device is
    src/asset.rs, compat.rs       what a file is, and whether it runs here
    src/source/                   one file per place apps come from
    src/catalog.rs                search, browse and details across the sources
    src/merge.rs, rank.rs         one app from several sources; search order
    src/similar.rs, advice.rs, safety.rs, guard.rs
                                  similar apps, an app's page in short, what each source
                                  does to keep the person safe, an app changing hands
    src/recipe.rs, runrecipe.rs   recipes, and run recipes for Windows programs on Linux
    src/library.rs, dirs.rs       the library every Crumpet client shares (library.json),
                                  and the folders things are kept in
    src/http.rs, demo.rs          the network behind one trait; the made-up catalog
                                  behind --demo and the tests
    data/                         the lists the store carries (see data/SOURCES.md)
  crates/accounts   crumpet-fetch-accounts: the person's accounts
    src/secrets.rs                where sign-ins are kept (the keyring, else a private file)
    src/steam_account.rs, gog_account.rs, github_login.rs    signing in
    src/sync.rs, wishlist.rs, price_watch.rs
                                  a library on several devices, wishlists, price cuts
  crates/install    crumpet-fetch-install: installing
    src/install/, needs.rs        planning an install and carrying it out
    src/winrun.rs, umu.rs         Windows programs on Linux
    src/os.rs, storage.rs         the system's own updates; what the store's files take up
    src/torrent_client.rs, qbittorrent.rs    torrents
  crates/cli, crates/signin       the `crumpet-fetch` command; the sign-in window
```

To add a source, start in Fetch from a small one such as
`crates/fetch/src/source/snap.rs`. To
add something the interface can do: declare the property or callback in
`ui/types.slint`, use it in the layouts (all three: `tests/parity.rs` holds them to
it), connect it in `src/wiring.rs`, and write the method in the module it belongs to.

More to read:

| | |
|---|---|
| [DESIGN.md](DESIGN.md) | The design, its trade-offs, and what is still open |
| [COMPARISON.md](COMPARISON.md) | Crumpet Store next to other stores, feature by feature |
| [ANDROID.md](ANDROID.md) | Building and running the Android package |
| [BROWSER.md](BROWSER.md) | What Crumpet Store asks of Crumpet Browser on a TV |
| [OWN-SOURCES.md](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/OWN-SOURCES.md) | The format of a list of apps on your own server (in Fetch) |
| [RECIPES.md](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/RECIPES.md) | Recipes: how an app is fetched from its maker's website, and how they are shared (in Fetch) |
| [RUN-RECIPES.md](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/RUN-RECIPES.md) | Run recipes: what a Windows program needs in order to run on Linux (in Fetch) |

## Where Crumpet Store keeps things

| | Linux | Windows | macOS |
|---|---|---|---|
| The store's settings and recent searches | `~/.config/crumpet/store/settings.json` | `%APPDATA%\crumpet\store\settings.json` | `~/Library/Application Support/crumpet/store/settings.json` |
| The library, shared by every Crumpet client | `~/.config/crumpet/library.json` | `%APPDATA%\crumpet\library.json` | `~/Library/Application Support/crumpet/library.json` |
| The `crumpet-fetch` command's own settings | `~/.config/crumpet/fetch/settings.json` | `%APPDATA%\crumpet\fetch\settings.json` | `~/Library/Application Support/crumpet/fetch/settings.json` |
| Sign-ins | The system's keyring, under "Crumpet". Without one: `library.json`, and `secrets.json` beside it | same | same |
| Downloads | `~/Downloads/crumpet` | same | same |
| AppImages | `~/Applications` | | |
| Cache | `~/.cache/crumpet` | `%LOCALAPPDATA%\crumpet` | `~/Library/Caches/crumpet` |
| Its own menu entry | `~/.local/share/applications/io.github.oncrumpet.store.desktop` | | |

Only the Linux column has been tried. A demo keeps files of its own beside these
(`demo-settings.json`, `demo-library.json`). Bilby's folders (`…/bilby`, as Crumpet
Store was called until 0.5.2) are moved to these the first time Crumpet Store starts,
and the one file Bilby kept (`state.json`) is shared out between the first two.
