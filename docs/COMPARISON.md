# Crumpet Store next to other stores

What other stores for release files and packages offer, and where Crumpet Store stands on each
point. Written 2026-11-20, when Crumpet Store was still called Bilby. What it says of
the other stores is as of that date and has not been looked at again; what it says of
Crumpet Store was set against the code on 2026-12-10.

**How this was researched.** Only GitHub was reachable from where this was written, so
everything about other products comes from their repositories: READMEs, release notes
and metadata files. Project websites, F-Droid pages and wikis could not be opened. Each
claim names where it was read; nothing here was checked by running the other apps.
Release notes were read through a summarising tool, so wording is paraphrased.

Sources:

- **Komi Store** (formerly GitHub Store), the closest competitor:
  [README](https://github.com/komi-store/komi-store),
  [store listing text](https://raw.githubusercontent.com/komi-store/komi-store/main/fastlane/metadata/android/en-US/full_description.txt),
  [README at 1.7.0](https://raw.githubusercontent.com/komi-store/komi-store/1.7.0/README.md),
  [release notes 1.7.0 to 1.9.4](https://github.com/komi-store/komi-store/releases)
- **Obtainium**: [README](https://raw.githubusercontent.com/ImranR98/Obtainium/main/README.md),
  [interface strings](https://raw.githubusercontent.com/ImranR98/Obtainium/main/assets/translations/en.json)
- **UniGetUI**: [README](https://github.com/marticliment/UniGetUI)
- **Gear Lever**: [README](https://raw.githubusercontent.com/mijorus/gearlever/master/README.md);
  **AppImageLauncher**: [README](https://github.com/TheAssassin/AppImageLauncher);
  **AppImageUpdate**: [README](https://github.com/AppImageCommunity/AppImageUpdate)
- **GNOME Software**: [README](https://raw.githubusercontent.com/GNOME/gnome-software/main/README.md);
  **KDE Discover**: [README](https://raw.githubusercontent.com/KDE/discover/master/README.md)
- **Zapstore**: [README](https://raw.githubusercontent.com/zapstore/zapstore/master/README.md);
  **AM**: [README](https://raw.githubusercontent.com/ivan-hc/AM/main/README.md)

## Where Crumpet Store is ahead

| | Crumpet Store | Others, as far as their pages say |
|---|---|---|
| Release files **and** distribution packages in one store | GitHub, GitLab, Codeberg, the AUR, the repositories of pacman (incl. CachyOS), apt, dnf and zypper systems, Flathub, the Snap Store, winget, Homebrew | None of the stores read combines release files with the AUR and system repositories |
| TV interface | Yes, remote-only | None mentions one |
| No server of its own | Yes: serverless and client-only, talks only to the sources. An optional account, affiliate links and sponsored apps are planned; each will be optional and can be switched off | Komi has relied on its own service for sign-in, discovery and caching since 1.8.0, with live GitHub as fallback |
| Says why a file is hidden | Yes, per file | Not described elsewhere |
| Notices an app changing hands | Yes: a new publisher, or an AUR build that starts running an install script or downloading from a new host, is said on the page and asked about before the update | Not described elsewhere |
| Similar apps from every source's own tags, set side by side | Yes | GNOME Software and Discover suggest within one catalog; none read compares across sources |
| Linux package format, libc and emulation in the match | Yes | Komi describes CPU and OS matching |
| Command-line twin | `crumpet-fetch`, the command of Crumpet Fetch, the engine Crumpet Store is built on. A separate download, from [Fetch's releases](https://github.com/OnCrumpet/Crumpet-Fetch/releases); it reads and writes the same library | UniGetUI, Gear Lever, AM have one; Komi and Obtainium do not describe one |

## Feature by feature

Status: **Yes** = in Crumpet Store; **New** = added in the change that added this document;
**Not yet** = a gap worth closing; **By design** = left out on purpose.

### Sources

| Feature | Who has it | Crumpet Store |
|---|---|---|
| GitHub Releases | Komi, Obtainium | Yes |
| Codeberg | Komi, Obtainium | **New** (search, open by link, device matching) |
| Self-hosted Forgejo/Gitea, added by URL | Komi | Not yet. The Codeberg code already speaks the Forgejo API; what is missing is letting the user add a host |
| GitLab, F-Droid repositories, SourceHut, others | Obtainium | GitLab and F-Droid: yes. SourceHut: not yet |
| Private repositories with per-host tokens | Komi, Obtainium | Partly: one GitHub token |
| System package managers | UniGetUI, GNOME Software, Discover | Yes for pacman, apt, Flatpak (Flathub), Snap, winget and Homebrew casks, and for dnf and zypper, whose installs have been tried least |
| AUR | none read | Yes |

### Discovery and search

| Feature | Who has it | Crumpet Store |
|---|---|---|
| Featured apps by category | GNOME Software, Discover; Komi (topics) | Yes, from a list shipped with the app |
| Trending / hot / most popular feeds, daily explore feed, top charts | Komi | **By design**, for now. Komi serves these from its own backend. Doing it client-side costs one GitHub request per candidate to check for usable files, which the anonymous limit (60 an hour) cannot carry. Worth revisiting for users with a token |
| Only apps with something installable are listed | Komi | Yes, and matched to the device, not just "has an installer" |
| Search with history | Komi | Yes |
| Filters by language and sort order | Komi | Not yet |
| Paste a link to open a project | Komi (clipboard detection) | Yes (pasted into search; the clipboard is not read unasked) |
| Hide projects you have seen or do not want | Komi | Not yet |
| A misspelt search is set right; a search for a job finds the apps for it | Google Play, Microsoft Store | **New**: from names and groups Crumpet Store already holds, with no service asked |
| Similar apps on an app's page | Play, App Store, GNOME Software | **New**: from each source's own tags and Crumpet Store's groups of apps of a kind, with a side-by-side comparison |

### App page

| Feature | Who has it | Crumpet Store |
|---|---|---|
| What the project says about itself | Komi (fully rendered README) | **New**: the start of the README as plain text. Headings, pictures and tables are not rendered |
| Release notes, stars, licence | Komi | Yes |
| Pick any older release | Komi, UniGetUI | Yes (the releases that have a file for the device) |
| Files listed with platform and size | Komi | Yes, plus the reason for each hidden one |
| Screenshots | GNOME Software, Discover | Yes: Flathub's for Flathub apps, and up to four found in a GitHub project's README |
| Download counts, installs, verified developer | Komi (downloads), Flathub, Play, App Store | Yes, wherever the source publishes them; each is labelled with what it counts |
| Rating breakdown by stars | Play, App Store, Flathub | Yes |
| Whether the app is still maintained, in one line | not described elsewhere | **New**: actively maintained, quiet or no longer maintained, from its releases and what its source says |
| Why this source, and how the others differ | not described elsewhere | **New** |
| Updating the operating system | GNOME Software, Discover | Yes on pacman, apt, dnf and zypper systems, for Flatpak, and for firmware where fwupd is installed. No distribution release upgrades (Ubuntu's is announced, not made), no updates applied during a restart |
| Ratings | GNOME Software, Discover | Yes, from the same service they use (ODRS), for Flathub apps and distribution packages. One file a day; the service never learns which apps are viewed |
| Written reviews | GNOME Software, Discover | Yes, read and written. Opening an app that has reviews tells the ratings service which app it was; no user id is sent. A review written in Crumpet Store goes to that service, or is posted on Steam or GOG under the person's own account there; for stores that take reviews only in their own box, the page is opened. Written against stand-ins: nobody has yet sent a real review |
| Developer profile, issues and pull requests, security advisories | Komi | **By design**: the project page is one click away and does it better |
| Translating READMEs and notes | Komi | Not yet. (Reviews are translated, on the device) |

### Installing

| Feature | Who has it | Crumpet Store |
|---|---|---|
| Picks the file for the device | Komi, Obtainium | Yes |
| Checksum checked against what the host publishes | Komi | Yes |
| Signature, certificate or attestation checks | Komi, Obtainium, AppImageUpdate, Zapstore | Not yet for the apps it installs. For its own update, on Linux only: the new copy is put in place only where GitHub's signed build record (an attestation) says this repository's release workflow built it |
| Shows what will happen before doing it | not described elsewhere | Yes |
| AppImage in the app menu | Gear Lever, AppImageLauncher, AM | **New**; the replaced version's file is deleted on update |
| Silent install on Android (Shizuku, root) | Komi; Obtainium and Zapstore in the background | Not silent: Crumpet Store hands the file to Android's own installer, which asks each time. Installing without asking (Shizuku, root): not yet |
| Pause and resume downloads | Komi | Yes: carried on only if the server still has the very same file |
| Download mirrors | Komi | **By design** for now: a mirror is a third party serving the files |
| Proxy | Komi (settings screen) | From the `HTTPS_PROXY` / `ALL_PROXY` environment variables, which the HTTP library reads; untested behind a real proxy, and there is no settings screen |
| Bulk install | UniGetUI | Yes for favourites ("Install them all"), which is also how a list brought from another device or from `winget export` arrives |

### Updates

| Feature | Who has it | Crumpet Store |
|---|---|---|
| Check for updates, update one or all | most | Yes |
| Skip a version / ignore updates | Komi, Obtainium, UniGetUI | Yes: skip the waiting version, or keep an app at the version installed until told otherwise |
| Pre-release channel | Komi, Obtainium | Yes, as one setting (Komi also has it per app) |
| Checks in the background with notifications | Komi, Obtainium, UniGetUI, Gear Lever, GNOME Software | Yes: Crumpet Store can wait in the system tray, check on its own and say what is waiting |
| Updates installed without asking | Komi, Obtainium, UniGetUI, Zapstore | Yes, when switched on in Settings; what needs the person is left for them |
| The store updates itself | not described | On Linux, yes: the new AppImage is put in place and a restart offered. On Windows, macOS and Android it finds its update and offers it as any app's, and the system's installer takes the file |

### Library

| Feature | Who has it | Crumpet Store |
|---|---|---|
| Favourites kept on the device | Komi | **New** |
| Starred repositories from an account | Komi | **By design**: needs sign-in |
| Export and import | Komi, Obtainium, UniGetUI | Yes, in Settings and from `crumpet-fetch` (Crumpet Fetch's command). A list brought in becomes favourites, not "installed". Not Obtainium's format |
| One list of what is being installed, queued and done | UniGetUI | **New**: Activity, at the top of the Library |
| What the store's files take up, and leftovers | Warehouse (Flatpak data) | **New**, for what Crumpet Store itself placed; spent installers are removed when asked |
| Adopt apps that are already installed | Komi | Partly: Flatpaks, snaps, Steam games and the system's packages are listed, and can be opened, updated and removed. On Linux, AppImages already on the computer can be looked for and taken on, where the file says for itself where its updates come from. Programs on Windows are not looked for |
| Recently viewed, categories | Komi, Obtainium | Categories: yes. Recently viewed: not yet |

### Everything else

| Feature | Who has it | Crumpet Store |
|---|---|---|
| Sign-in | Komi (optional) | No Crumpet Store account today, and none will ever be needed; an optional one is planned (see the README). Signing in to GitHub, Steam or GOG is optional and stays between the device and that service |
| Light and dark themes | Komi (plus AMOLED, dynamic colour, skins) | Yes (light, dark, follow the system) |
| Translated interface | Komi (14 languages), Obtainium | Yes: twelve languages, not yet checked by native speakers |
| Keyboard, remote and screen-reader use | not documented elsewhere | Keyboard and remote: yes, tested. Screen readers: every control has a tested label, and on Linux a check in CI finds the buttons over AT-SPI, as Orca does; Orca itself has not been tried |
| Android, Windows, macOS, Linux apps you can download today | Komi | Yes, for all four. Linux is the system it has been used on most; see the README for what has been tried where |

## What to do next, in order

1. **Trying the Android package on real phones and TVs.**
2. **Self-hosted Forgejo/Gitea hosts** and a second token.
3. **Reading Obtainium's export format** when importing a library.
4. **A native speaker's review** of each translation.
