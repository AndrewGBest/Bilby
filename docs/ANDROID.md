# Crumpet Store on Android

One package serves phones, tablets and TVs with a 64-bit ARM processor. It is the
same Rust program as on a desktop, running inside a single Android activity, with the
phone layout on a phone and the TV layout on a TV.

Crumpet Store is a new app on Android (`io.github.oncrumpet.store`), installed beside
Bilby, as it was called until 0.5.2, where that is there. Nothing comes across from
Bilby: the library, the favourites and the settings start empty, and a sign-in is made
again. (On a computer Bilby's folders are moved; Android keeps each app's files from
every other app.)

## What works

| | State |
|---|---|
| Starting, searching, opening an app's page | Run for real in an Android 14 emulator |
| F-Droid and Google Play as sources | Shown. Google Play is handed over to; Crumpet Store does not search it |
| Opening a link or another store's page | Through Android's own "view" request (`crates/app/src/android.rs`) |
| Installing a downloaded `.apk` | Through Android's own installer, which asks the person each time. Run for real in an Android 14 emulator (an F-Droid app, start to "Installed") |
| A real phone or an Android TV | Not tried |

## Build it

You need the Android SDK and NDK, and `cargo-apk`:

```sh
rustup target add aarch64-linux-android
cargo install cargo-apk --locked

# With the SDK's command-line tools:
sdkmanager "ndk;30.0.16248370" "platforms;android-34" "build-tools;34.0.0"

export ANDROID_HOME="$HOME/Android/Sdk"
export ANDROID_NDK_ROOT="$ANDROID_HOME/ndk/30.0.16248370"
```

The NDK version matters: the drawing library underneath (Skia) comes ready-built
against that one and no older one.

Then, from `crates/app`:

```sh
cargo apk build --lib            # a debug package, signed with the debug key
cargo apk run --lib              # build, install on the connected device and start it
```

CI builds with `cargo-apk` 0.10.0.

For an emulator on a PC, add `--target x86_64-linux-android` (and the Rust target of
the same name).

The package's settings (its name, permissions, the launcher entries for a phone and
for a TV's home screen) are in `crates/app/Cargo.toml` under
`[package.metadata.android]`. Its icon and TV banner are in `packaging/android/res`.

The small part that has to be Java (handing a package to Android's installer) is
`crates/app/android/java`, built into `crates/app/android/installer.dex`, which is
committed so that building needs no Java. After changing the source, rebuild it with
`scripts/android-dex.sh`; CI checks that the two still match.

## How it differs from the desktop program

- The entry point is `android_main` in `crates/app/src/lib.rs`, not `main.rs`. It
  names the folders Crumpet Store may use (the app's own storage) and builds the same
  `Options` the desktop program does. **It is only compiled for Android**, so a
  change to `Options` or `Dirs` that compiles on a desktop can still break it; CI
  builds the Android library on every push to catch that.
- There is no sign-in window, no system tray, and none of Crumpet Store's own torrent
  client. (The `crumpet-fetch` command is Crumpet Fetch's, and is not released for
  Android.)
- There is no system keyring of the kind a desktop has: sign-ins are kept in the
  app's own storage, which Android keeps from other apps.
- Crumpet Fetch is built in with its real network client. On its own, Fetch must also
  keep compiling for Android without it (`--no-default-features` on `crumpet-fetch`),
  which Fetch's CI checks.

## Releases

The `Release` workflow builds the package and signs it with the project's key, which
is kept in the repository's secrets (`ANDROID_KEYSTORE_BASE64`,
`ANDROID_KEYSTORE_PASSWORD`). Without the key the release goes ahead with no Android
package. A package signed with a different key cannot update an installed one, so the
key must not be replaced.
