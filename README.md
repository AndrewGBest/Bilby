<p align="center">
  <img src="docs/social-preview.png" width="880" alt="Banner: Crumpet Store, one store for all your software, wherever it comes from, beside its Discover page">
</p>

<h1 align="center">
  <img src="docs/logo.png" width="40" alt="Crumpet Store logo: a shopping cart carrying app tiles, coming out of a round portal on a blue tile"> Crumpet Store
</h1>

<p align="center">
  <b>One store for all your software, wherever it comes from.</b><br>
  Stores, package managers, developers' release pages and torrents, in one place,<br>
  with a plain word on how far each of them can be trusted.<br>
  For Linux, Windows, macOS and Android, on a desktop, a phone or a TV.<br>
  Serverless and client-only: no Crumpet Store account, no server of ours, no tracking.
</p>

<p align="center">
  <a href="https://github.com/OnCrumpet/Crumpet-Store/releases/latest"><img src="https://img.shields.io/github/v/release/OnCrumpet/Crumpet-Store?label=release" alt="Latest release"></a>
  <a href="https://github.com/OnCrumpet/Crumpet-Store/actions/workflows/ci.yml"><img src="https://github.com/OnCrumpet/Crumpet-Store/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-GPL--3.0--only-blue" alt="Licence: GPL-3.0-only"></a>
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#what-you-can-do">What it does</a> ·
  <a href="#know-what-you-are-installing">Safety</a> ·
  <a href="#where-apps-come-from">Sources</a> ·
  <a href="#how-ready-is-it">Status</a> ·
  <a href="docs/DEVELOPMENT.md">Build it</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

![Crumpet Store's Discover page on a desktop](docs/screenshots/desktop-discover.png)

## The idea

Software is scattered. One app is in your system's package manager, another on a
store, a third is a page of 18 download files where you have to work out which one is
yours, a fourth is a torrent somebody linked to.

**Crumpet Store is one store over all of them.** It does not keep a list of approved apps of
its own. It searches the places your device can install from, live, and shows what it
finds as one catalog:

- **Package managers**: winget, Homebrew, Flathub, the Snap Store, your Linux
  distribution's repositories, the AUR.
- **Other stores**: Steam, GOG, the Mac App Store, the Microsoft Store, Google Play,
  F-Droid.
- **Developers' own release pages**: GitHub, GitLab, Codeberg, and apps fetched from
  their makers' websites.
- **What you bring yourself**: a list of apps on your own server, a website added
  like an app, a magnet link or a `.torrent` file.

For each app it works out what fits your system, your processor and the kind of
device you are on, shows only what runs there, and gives it one **Install** button.
One app is one result, however many sources have it. The
[full list of sources](#where-apps-come-from) is below.

| On a desktop | On a phone | On a TV |
|:---:|:---:|:---:|
| <img src="docs/screenshots/desktop-details.png" alt="An app's page on a desktop"> | <img src="docs/screenshots/mobile-details.png" width="220" alt="An app's page on a phone"> | <img src="docs/screenshots/tv-home.png" alt="The home screen on a TV"> |
| Mouse and keyboard | Touch | Remote only |

<sub>The screenshots show the built-in demo catalog. The apps in it are made up.</sub>

## Know what you are installing

Sources are not equally careful, and a store that mixes them should say so. Every
app's page has a card of security details about the source it comes from, in plain
sentences and always in the same order: its review process, how the app is built, how
the download is checked, what the app can reach once installed, and who keeps it up
to date. A tick is a protection, a dash is worth knowing, a triangle is a risk, and
the card's heading counts each.

![The security details of a Flathub app and of an app from GitHub, one above the other: what protects you, what is a risk, and what is worth knowing](docs/screenshots/desktop-safety.png)

- **It follows the file, not only the source.** A system package from GitHub says it
  installs with administrator rights; an AppImage says it is not sandboxed; a Flathub
  app lists its permissions under Access (Files, Network, Devices); a snap says
  whether it is confined.
- **Sources can be compared.** Where the same app comes from several, their cards
  open side by side, with a button to switch.
- **Settings has the same cards** for every source, next to the switch that turns
  the source off.
- **The first install from a source nobody reviews** (GitHub, GitLab, Codeberg, the
  AUR, a list of your own, a recipe, a torrent) is preceded, once, by a short word on
  what is different there.
- **The source's own page is one press away**, so the code or the build script can be
  read before it runs. On a TV it opens in Crumpet Browser.
- **The verdict is in view, the evidence one press below.** Under an app's figures a
  line says the card in a few words ("Reviewed by Flathub · Sandboxed", "Not reviewed
  · Not sandboxed"), and pressing it opens the card. For a torrent, an AUR package, a
  maker's website and your own lists the card starts open.
- **A change of hands does not pass unnoticed.** Crumpet Store remembers who published each
  app it installs and, for an AUR package, where its build downloads from and
  whether it runs a script on install. If that is different at the next update, the
  page says so, the update asks first, and Crumpet Store does not make it by itself.

Each line is a fact about the place or the file, written by Crumpet Store from how each
source describes itself. It is not a verdict on any one app, and nobody at those
sources has reviewed the wording.

## Download

Get the newest version from the [releases page](https://github.com/OnCrumpet/Crumpet-Store/releases/latest).
One file per system, and each runs as it is:

| Your system | File to download | To start it |
|---|---|---|
| **Linux** (x86_64) | `crumpet-store-…-x86_64.AppImage` | Make it executable (`chmod +x`, or tick "executable" in the file's Properties), then open it |
| **Windows** (x64) | `crumpet-store-…-x86_64-windows.exe` | Open it. Windows will warn about an unknown publisher: choose *More info*, then *Run anyway* |
| **macOS** (Apple silicon) | `crumpet-store-…-aarch64-macos.dmg` | Open it and drag Crumpet Store to Applications. The first time, right-click the app and choose *Open* |
| **Android** phone, tablet or TV (64-bit ARM) | `crumpet-store-…-android-arm64.apk` | Open it and allow your browser or file manager to install apps when Android asks |

On Linux, Crumpet Store adds itself to your app menu the first time it runs.

> [!NOTE]
> The files are not signed by a registered developer yet, which is what the Windows and
> macOS warnings are about.

There is no Flatpak ([why not](docs/DESIGN.md#appearing-among-the-devices-apps)).
The Android package is new and has only been run in an emulator; see
[how ready it is](#how-ready-is-it).

Each release lists a `SHA256SUMS` file to check a download against, and
[SECURITY.md](SECURITY.md) says how to check where a file was built.

## What you can do

**Choose between apps**

- Every app's page lists **similar apps**: others that do the same job, found from
  each source's own tags (Flathub's categories and keywords, a GitHub project's
  topics, the AUR's keywords, the Snap Store's categories, GOG's genres, Steam's
  "more like this") and from groups of apps of a kind that Crumpet Store keeps. Each says
  its rating, price, licence and how its source keeps you safe, and on a computer
  they can be set side by side with the app on the page.
- One line says whether anyone still looks after an app: actively maintained and
  how often versions come, quiet, or no longer maintained.
- Where an app has several sources, its page says why the one shown was shown
  first and what would be different from each of the others.
- A Windows game on Steam says whether it runs on Linux, in green, amber or red,
  by what players report.

**Find an app**

- Search whole catalogs at once, not a hand-made list: everything in winget and the
  Microsoft Store on Windows, Homebrew and the Mac App Store on a Mac, Flathub, the Snap Store and your
  distribution's repositories on Linux (tens of thousands of packages on a typical
  system), plus Steam and every project with releases on GitHub and GitLab.
- Or browse the home page. It opens with the apps and sites nearly everyone looks for
  (a browser, a video player, the big names), each in the version for your device
  and chosen for the kind of device it is: things to watch and play on a TV, a
  browser and the usual first installs on a computer. It is a list of about 140,
  chosen by people, which you can switch off in Settings. Below it are
  web apps by purpose and, on Linux, what is popular and trending on Flathub.
- One app is one result, even when several sources have it. Its page shows which
  source the button uses and lets you switch.
- Different ways to use the same service are gathered on one page: for YouTube,
  Spotify, Discord and ten or so others, the website as a web app, the service's own
  app and the best-known ones by others, so you can pick what suits your device.
- A search forgives a slip of the fingers and says which name it used instead, and
  one that describes a job ("edit a pdf") starts with the apps known for it. Every
  kind of app can be browsed from the Search page.
- Narrow a search to one source, or switch off in Settings the sources you never
  want. The app with exactly the name you typed comes first; after that, how many
  people use an app counts for more than how its name is spelt. On a TV a search
  fills the page: top results, then rows for apps, games, web apps and packages.
- Adult content is part of the catalog and handled with care. In a search it has a
  section of its own, each item covered until you choose it, and choosing one asks
  you to confirm you are an adult. It appears on the home page only if you ask for
  that. Those who want no cover at all can switch it off.
- **Family mode** removes adult content altogether, and gambling and piracy sites
  with it: not listed, not covered, not openable. It can be set for an age (up to 7,
  12 or 16), which also leaves out what is rated for older children. A four-digit **PIN** can guard that, the other family settings, adult
  content, and, if you want, installing or removing anything.

**Install it**

- One button installs it. For a downloaded file, Crumpet Store fetches the right one for your
  device and hands it to your system's installer: an `.exe` or `.msi` on Windows, a
  `.dmg` or `.pkg` on macOS, a package, AppImage or Flatpak on Linux. For a package
  from winget, the Snap Store or your distribution, it runs the install itself, and
  your system asks for your password when one is needed.
- Packages from the AUR are built by Crumpet Store itself, with no terminal: it fetches the
  build script, installs what the build needs, builds the package and installs it,
  saying which step it is at. The only thing to answer is your system's password.
  What a script needs from the AUR is built first.
- A torrent you bring (a pasted magnet link, or a `.torrent` file by its place or
  address) gets a page like any app's, and **Download** fetches it with Crumpet Store's own
  torrent client into your downloads folder, saying how far it has got. Nothing in
  a torrent is opened or run by Crumpet Store without asking.
- Crumpet Store adds no torrent sites of its own. A search finds torrents in three places
  only: the torrents makers publish for their own software, the Internet Archive
  (below, on until you switch it off), and what you add yourself. In Family mode it
  finds none but the makers' own.
- To search for torrents, add search plugins made for qBittorrent in Settings: each
  is a small program for one site, written by somebody else and chosen by you. What
  they find shows in a search beside everything else. They need Python, and on Linux
  they are run shut in, with the network and none of your files.
- A search also covers the software the Internet Archive offers by torrent, where its
  uploader tagged it with a licence to share it under. Each is marked "Uploader-tagged
  free to share": the tag is the uploader's word, and nobody checks it. What an
  uploader stated no rights for is marked "Uploader stated no rights". Settings
  switches either off.
- If you run Prowlarr or Jackett, give Settings its address and API key and a search
  also asks it, with every site you set up there.
- Another client can take them instead: the torrent app on the device, or your own
  qBittorrent. Give Settings the address, name and password of its web interface, and
  torrents go straight to it, their pages show how far they have got, and a search
  also asks the plugins installed in it. [Crumpet Store's own client is not on Android yet.]
- Downloads are checked against the checksum the source publishes, when there is one.
- Crumpet Store checks what an app needs before you download it. An AppImage on a Linux system
  without FUSE 2 says so on its page, and Crumpet Store deals with it: it installs the missing
  piece from your distribution along with the app, or, where that cannot be done,
  unpacks the app so that it runs without it. On a read-only system such as Fedora
  Kinoite or Silverblue, Crumpet Store adds FUSE on top of the system image with the system's
  own tool and offers to restart now or later, since it works from the next restart.
  Either way there is nothing for you to go and do. [The read-only path is written
  from Fedora's documentation and has not yet been run on such a system.] An app that closes the moment it starts is reported with
  the reason.
- Every other file and every older version is one press away, never hidden for good.
- For things only another store can install (Steam, the Mac App Store, the Microsoft
  Store), Crumpet Store opens
  that store's app on the right page and lets it take over. Buying, downloading and
  updating happen there, not in Crumpet Store. If Steam itself is missing, Crumpet Store offers to
  install it.
- Optionally, sign in to Steam or GOG to have the games you already own marked
  Owned. For Steam you choose how on every device: scan a QR code with the Steam app
  on your phone, or sign in on Steam's own page in a small browser window (Crumpet Browser
  on a TV). Crumpet Store never sees your password. It keeps the list of what you own and how
  long you have played, and the keys it needs, where your sign-ins are kept: GOG's key
  to your account, and for Steam a Web API key if you agree; Steam's sign-in window
  also stays signed in, until you sign out.
- On Linux, Windows programs from winget's catalog can be installed too. They run
  through Proton, the compatibility layer Steam uses, which Crumpet Store sets up.
- Websites can be added like apps. On a computer they open in a window of their own,
  in your default browser when it can do that and otherwise in another browser that
  can; on a Linux TV they open in
  [Crumpet Browser](https://github.com/OnCrumpet/Crumpet-Browser), a browser made for remotes.

**Say what you think of it**

- Read ratings and reviews on an app's page, and write a review of your own from a
  desktop or a TV. Where an app can be reviewed in more than one place, you choose
  which, or all of them.
- Reviews come in your language first, and one in another language can be translated
  where it stands. The translating is done on your device, by the open models
  Firefox's translator uses; the first translation from a language asks before it
  fetches that language's pack (15 to 37 MB), and no part of a review is sent anywhere.
- A review of a Steam or GOG game is posted on Steam or GOG itself, under your own
  account there: you write it and press "Post on Steam". The store's own page sends
  it, inside Crumpet Store's small sign-in window, so Crumpet Store never holds your sign-in; the
  window only shows itself when you need to sign in. The App Store, Google Play
  and the Microsoft Store take reviews only in their own box, so for those Crumpet Store
  copies your words and opens the page.

**Keep everything up to date**

- The Library lists what you installed through Crumpet Store and tells you when something
  newer is out. On a desktop it also lists the apps that got onto the device some
  other way, and can remove them.
- Update one app or all of them, skip a version you do not want, or keep an app at
  the version you have: with "Other versions and files" that is the way back to one
  that worked.
- The Library starts with an Activity list: what is being installed, what waits its
  turn, the system's update, your downloads, and how the last installs ended. On a
  computer, what is under way shows at the foot of the sidebar on every page.
- Settings says what Crumpet Store's own files take up, clears installers left behind once
  their apps are installed, and saves your list of apps to carry to another device
  of any system, where they arrive as favourites.
- That includes what came from the AUR: every AUR package on the computer is in the
  Library, and one with a newer version there is rebuilt from the Update button.
  Snaps are listed too, and update themselves.
- On Linux, Crumpet Store can update the system itself too, through pacman, apt, dnf, zypper
  and Flatpak, and the device's firmware where fwupd is installed. "Update all" does
  everything (apps, system, firmware); the system, the firmware and the apps each have
  a button of their own as well. On Ubuntu it says when a newer release is out.
- A download can be paused and carried on later, and each app can be set to update by
  itself or never, whatever the setting for all of them says.
- Your list of apps can live in a folder you keep in sync between your devices
  (Syncthing, Nextcloud, Dropbox): what one device adds, the others offer. A list from
  a Windows computer (`winget export`) can be brought in from Settings; either way the
  apps arrive as favourites, which can be installed in one go.

**Use it from the sofa**

- The TV layout is driven with a remote: arrows, OK and Back. Home opens on a wide
  search bar with the apps below it; Library, Settings and the device's own page are
  tabs along the top. An app's page is a column to move down through: its
  buttons, a row of pictures (OK shows one large), the description (OK opens it, with
  any links to follow), a row of reviews, and its details. Today that means a
  computer connected to a TV, or an Android TV.
- Typing, the system's password and writing a review all work with the remote, on a
  keyboard drawn on screen.

## Where apps come from

Each source only appears on devices it applies to. A Windows user never sees the AUR.

| Source | Shown on | What you get |
|---|---|---|
| **GitHub Releases** | Windows, macOS, Linux | Any project, open source or not, that publishes files with its releases |
| **GitLab** | Windows, macOS, Linux | The same, for projects on GitLab.com |
| **winget** | Windows; Linux through Proton | The Windows Package Manager's catalog. On Linux, the programs whose installers Proton can run |
| **Homebrew** | macOS | Thousands of Mac apps. Crumpet Store downloads each from its publisher and checks it; Homebrew itself is not needed |
| **Flathub** | Linux with Flatpak | Its whole catalog, with ratings, reviews and install counts. An app's add-ons (another Proton for Steam, a plugin) are listed on its page, each installed and removed from a page of its own |
| **Your distribution** | Arch (pacman), Debian and Ubuntu (apt), Fedora (dnf) and openSUSE (zypper) families | Every package your system is already set up to install |
| **The AUR** | Arch-based systems | Community build scripts, built and updated by Crumpet Store without a terminal |
| **Snap Store** | Linux with snapd | Its whole catalog |
| **F-Droid** | Android | Its catalog of free Android apps |
| **Steam** | Windows, macOS, Linux | Games and apps, free and paid, with their prices. Crumpet Store hands over to the Steam app, which sells, installs and runs them |
| **Mac App Store** | macOS | Its catalog, free and paid, with prices and ratings. Crumpet Store hands over to the App Store app |
| **Microsoft Store** | Windows | Its catalog of apps, and the PC games the Xbox app sells, with prices and ratings. Crumpet Store hands over to the Store app |
| **GOG** | Windows, macOS, Linux | Games sold without copy protection, with prices, ratings and reviews; each device is offered the games made for it. A game is bought on its page on gog.com, which Crumpet Store opens. One you already own, once you have signed in to GOG, Crumpet Store fetches and sets up itself |
| **Google Play** | Android | An app's own page: rating, installs and price, for a pasted link and for about 75 well-known apps found by name. Google forbids programs from using its search, so Crumpet Store does not search Google Play. Crumpet Store hands over to Google Play |
| **Codeberg** | Windows, macOS, Linux | Projects by link and from the home page. Codeberg is turning away searches at the moment |
| **Makers' websites** | Everywhere | Apps that are on no store, fetched from where their maker publishes them by following a shared recipe ([how recipes work, and how to write one](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/RECIPES.md)) |
| **Torrents** | Windows, macOS, Linux | The ones you bring (a magnet link or a `.torrent` file), the Internet Archive's software (on unless switched off), and what search plugins, Prowlarr, Jackett or qBittorrent you add find. Handed to your torrent client. A torrent whose title names an app (VLC media player 3.0.20) is offered on that app's page as one more source of it, never the first; its page says that anyone can name a torrent anything |
| **Your own sources** | Everywhere | A list of apps on your own server or storage, added by its address ([how to publish one](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/OWN-SOURCES.md)) |
| **Web apps** | Everywhere | Websites added like apps: about ninety well-known ones recommended, a thousand more found by name, and any address you type. They open in your own browser, or in Crumpet Browser on a Linux TV |

## Your privacy

Crumpet Store is serverless: it runs entirely on your device, with no server and no account of
its own, so there is nobody for it to report to. Your library and your settings are
files on your device ([which, and where sign-ins are kept](PRIVACY.md#what-stays-on-your-device)).
Crumpet Store talks directly to the sources, and what leaves your device is what those
requests carry:

| When you | Crumpet Store contacts | It learns |
|---|---|---|
| Search or open an app | Every source switched on for your device (a search), or that app's source (opening it) | What you searched for or opened, and your network address, as with any website |
| Search | The Internet Archive, unless switched off (Settings › Sources › Torrents); and the search plugins, Prowlarr, Jackett or qBittorrent you added, which pass it on to the sites they search | What you searched for |
| See prices | The stores that sell (Steam, GOG, Microsoft, Apple, Google Play) | The country prices are asked for: the one chosen in Settings, or this device's |
| Keep a Steam or GOG game among your favourites | Steam or GOG, a minute after Crumpet Store opens and then about every six hours while it is open | Which of its games are asked about (the store's own numbers for them, up to fifty in one request) and the country prices are asked for, so that Crumpet Store can tell you when one goes on sale. No sign-in is sent with it, and a game you already have is not asked about |
| Open a Steam game | ProtonDB, besides Steam | Which game (its Steam number), to say how well it runs on Linux |
| Open Crumpet Store, or check for updates | The sources of the apps in your library, and GitHub for Crumpet Store's own releases | Which apps were checked for updates. Can be switched off for start-up |
| Use Crumpet Store | GitHub (AreWeAntiCheatYet's list of games their anti-cheat keeps off Linux, and the shared lists of recipes), and Microsoft for winget's index where Windows apps are offered | That someone fetched those lists: the anti-cheat list once a day, the others when the copy kept on your device is old |
| Open Crumpet Store | The stores switched on that keep lists of their own (Flathub, Steam, F-Droid, the Microsoft Store), for what is popular, new or on sale | That someone fetched those lists. Nothing about you or your device |
| Use Family mode with an age | Steam | The country its age ratings are asked for (the same as for prices), and, for a game your country does not rate, that Germany's rating was asked for |
| Type on a phone for a TV | Nobody outside your home: the TV answers a page to phones on your own network, at an address with a long random part, while its keyboard is open | Anyone on your home network who could watch its traffic could read what is typed, which is why passwords and keys are never offered this way |
| Keep your list in a synced folder | Nobody: Crumpet Store only writes a file into the folder you chose | Whoever can read that folder (a sync service, the other people it is shared with) can read which apps you have and your favourites |
| See a web app's tile | That website, and wherever it keeps its icon | That someone fetched its front page and icon, once; the icon is then kept on your device |
| Play a store's trailer for the first time | Cisco | That this device fetched Cisco's OpenH264, the video decoder Crumpet Store plays trailers with: Cisco's licence for it covers only a copy fetched from Cisco. Once; it is then kept on your device. Can be switched off in Settings › Privacy, and trailers then open in another player |
| Download a torrent | Everyone sharing that torrent, the trackers it names, and the network of torrent clients that finds them (the DHT) | **Your network address, and which torrent you are fetching: in public, to anyone who looks**, which is what copyright holders watch for. Crumpet Store tells the others it is "Crumpet Store" and its version. It never waits for others to connect, tells the local network nothing, and stops sharing when the download ends, unless you choose to keep sharing |
| Have ratings switched on | The ratings service GNOME and KDE use | That *someone* downloaded the full list of ratings, once a day |
| Open an app that has reviews | The same service | Which app's reviews were asked for. No user id is sent |
| Translate a review, the first time for a language | GitHub, where Crumpet Store keeps its copies of Mozilla's translation models (the repository `Crumpet-Store-Language-Packs`) | That this device fetched a language pack, and for which two languages. Asked first. The review itself is translated on your device and goes nowhere |
| Write a review | The ratings service GNOME and KDE use, for apps it covers | Your review, the name you chose to sign it with, your language, which system you use and which version of the app, and a random number made on this device, which the service needs to tell reviewers apart. The service keeps your network address in its log for five years ([its privacy page](https://odrs.gnome.org/privacy)); to have your reviews removed, give it that number, which Settings › Privacy shows. For a store that takes reviews only on its own page, Crumpet Store sends nothing: it opens the page |
| Post a review on Steam or GOG | Steam or GOG, from their own page in Crumpet Store's sign-in window | Your review, posted in public under your account there, as if you had written it on their site. The sign-in stays inside that window's own storage on this device, limited to that store's addresses; Crumpet Store hands the window your words and hears back only "posted" or why not. Sign out removes it |
| Sign in to Steam | Steam | That this device signed in, as with any browser or app. Optional. With a QR code, Steam gives Crumpet Store a key to the account, which Crumpet Store uses once to read the list (with how long you have played each game) and then discards; in a browser, no key leaves the sign-in window or is kept: the window asks Steam itself and hands on only the list and those times, and about once a day it asks again, unseen, for as long as Steam keeps that window signed in. Either way only the list of what you own and how long you have played each is kept, on this device, and Sign out removes it with the window's own Steam session. After a sign-in in Crumpet Store's window, Crumpet Store offers to keep a Steam Web API key for your account, to keep your hours up to date: only if you say yes, after you accept Steam's terms and approve it in the Steam app; it is kept where your sign-ins are kept (your system's keyring, or where there is none a file only you can read, which Settings then says), cannot buy or sell anything or change your account (whoever holds one can also see and decline your trade offers), and Sign out takes away a key Crumpet Store made |
| Sign in to GOG | GOG | That this device signed in. Optional. On a TV the sign-in page is shown by Crumpet Browser, which a remote can drive, and Crumpet Browser asks before it hands Crumpet Store the sign-in. GOG gives Crumpet Store a key to your account there, which Crumpet Store keeps where your sign-ins are kept (your system's keyring, where there is one) and uses to read what you own, to fetch a game's installer from GOG when you install one of those games, when you open the page of a game you own, to ask GOG how long you have played it, and, for a game run through Proton that has cloud saves, to bring its saves from GOG's cloud before it starts and send them there after it ends, and, on Linux, to hand to Comet while a GOG game you started from Crumpet Store runs and to tell GOG how long you played it (see below); signing out removes it |
| Have "Add wishlist games to Favourites" on (Settings, Accounts) while signed in to GOG or Steam | GOG; Steam | Your wishlist is asked for under your account: GOG's about a minute after Crumpet Store starts and then about every six hours while it is open, with the key GOG gave Crumpet Store; Steam's each time the list of what you own is read. Games new on it are added to your Favourites, on this device. GOG's is not asked in family mode, nor either with the switch off |
| Sign in to GOG on a TV with your phone | GitHub Pages, where the small page your phone opens is kept (`site/signin` in this repository); GOG, from your phone's own browser | GitHub learns that the page was opened, as any website does. **Not** which TV, nor the key: those come after the `#` of the address, which a browser sends to no server. What GOG's sign-in ends with is sealed in your phone's browser with a key that was shown only in the code on your TV's screen, and handed to your TV on your home network. Whoever sees that code on the screen has the key too, so scan it where you would type a password |
| Sign in to GitHub | GitHub | Which account is asking. Optional; it raises GitHub's hourly limit, and for that asks for no access to the account. Reporting a problem with a recipe, or voting on one, asks for more: GitHub's `public_repo`, which can write to your public repositories, because GitHub has no narrower way to let an app open an issue. The sign-in is kept where your sign-ins are kept (your system's keyring, or where there is none your library file, which only you can read), and Sign out removes it |
| Play a GOG game you started from Crumpet Store, on Linux, with "Record achievements in GOG games" on (Settings, Accounts) | GitHub, where Comet's makers publish it (when a GOG game is first installed or started); GOG | GitHub learns that this device fetched Comet, an open program that stands in for GOG Galaxy, and the stand-in for Galaxy's service that some Windows games look for first (put into each Windows game's own Windows once). GOG learns your account's name (Crumpet Store asks it once, to pass on to games) and gets what the game records while you play (achievements, statistics, leaderboard scores) under your account, as Galaxy would send it. While it runs, Comet also keeps a connection to GOG's notification service open, as Galaxy does, and each time it starts checks for GOG's own Galaxy files, which some games need, fetching them where they are missing or GOG has updated them (about 100 MB). Comet is given your GOG sign-in through a pipe, never on its command line or a disk, and ends once the last such game has, after sending GOG what the game recorded (it is given up to 20 seconds for that, and 3 when you sign out of GOG), or with Crumpet Store. It does not tell GOG how long you played: Crumpet Store does that (next row) |
| Play a GOG game you started from Crumpet Store, on Linux, with "Tell GOG how long you play" on (Settings, Accounts) | GOG | When the game ends, GOG learns under your account that you played it, when you started and for how many whole minutes, as GOG Galaxy and Heroic tell it; under a minute is not sent. Until GOG has it, that is kept on this device in a file only you can read, and sent when a game next ends, Crumpet Store next opens or you next sign in to GOG; signing out of GOG or switching this off deletes what was waiting, unsent |
| Install or update a Windows game from your GOG library on Linux | The umu database (Open Wine Components), which Proton's shared fixes for games are found by | GOG's number for that game, to ask whether the database knows it. Nothing of you or the device |
| Report a problem with a recipe, or vote on one | GitHub, in public, on the recipes' repository | Your GitHub name, and what the window says it will send before it does: the kind of system, and the Proton used |

Ratings and reviews can be switched off in Settings, which stops both requests.
[PRIVACY.md](PRIVACY.md) says the same in short, as a privacy policy.

Some installs accept a licence for you: winget's, a Windows program's whose installer
Crumpet Store runs quietly through Proton, and Microsoft's for the runtimes and fonts a run
recipe puts in. None is accepted unseen. The app's page lists each with where to read
it, Crumpet Store asks before the first install that accepts one, and Settings › Privacy keeps
every one you accepted, to read again.

### What may come later, and what will not change

None of this exists yet. It is planned, and written here so that it surprises nobody:

- **A Crumpet Store account, for those who want one.** It would be added in Settings like the
  sign-ins Crumpet Store already has (GitHub, Steam, GOG), and would bring extra features, some
  free and some paid. Crumpet Store will never ask you to make one.
- **Affiliate links and sponsored apps**, to help pay for Crumpet Store. An affiliate link tells
  a store that you came from Crumpet Store when you go there; a sponsored app is one its maker
  paid to have shown. Both can be switched off completely in Settings.

What does not change: the store itself (finding, installing and updating apps, your
library, your settings) works serverless and client-only, with no account and nothing
of Crumpet Store's to rely on. Anything that uses a server of Crumpet Store's own is optional, has its
own switch in Settings, and sends nothing while it is off.


Crumpet Store is not made by, endorsed by or affiliated with any of the stores and projects it
shows. Their names, logos and apps belong to their owners.

## How ready is it

Crumpet Store is early. It works on Linux, where it has been tried for real; much of the rest
is written and tested but not yet tried on a real machine. Plainly:

| | State |
|---|---|
| **Linux** | Works. Tried on Debian 13 and on Arch: real searches on GitHub, GitLab, Flathub, apt and Steam, and real installs. Search and package details also run for real on Fedora and openSUSE |
| **Arch** | Installed for real through the app from every source it has there: the repositories, the AUR (plain builds, ones that need other packages, a long build, updates, "Update all"), Flathub, the Snap Store, GitHub (AppImage, archive, Flatpak bundle, pacman package), GitLab, Codeberg, a recipe, a list of one's own and a web app. The password prompt was answered by a stand-in, so the prompt itself has not been exercised |
| **Installing distribution packages** | Run for real on Arch; the install commands were run for real on Fedora and openSUSE. Through the system's own password prompt it has not been tried on a real desktop |
| **Torrents** | Pages for a real magnet link and a real `.torrent` file work. Search plugins were run for real with a plugin written for the test, not yet with ones other people publish. Handing over to a torrent client has not been tried on a machine that has one |
| **Steam, Mac App Store, Microsoft Store** | Searching Steam and the Microsoft Store works for real. Handing over to the Steam, App Store or Microsoft Store app has not been tried on a machine that has them. The Microsoft Store is read through the service its own app uses, which Microsoft does not document for others and may change |
| **Signing in to Steam** | Done for real by the maintainer on Arch, in the browser way: the sign-in, the hours brought from it and the account's existing Web API key read from it. Making a new key there, and signing in by QR code, have not been tried yet. On a TV, the browser way also waits on a Crumpet Browser release |
| **Windows, macOS** | Downloads are published and the tests pass on both. Nobody has checked the window by eye yet, so expect rough edges |
| **winget** (Windows) | Written without a Windows machine to try it on. English-language Windows only |
| **Homebrew** (macOS) | Searching and choosing the right download work against the real catalog. Installing from it has not been tried on a Mac |
| **Android** (phone, tablet, TV) | A package is published. It has been run in an Android 14 emulator, not on a real phone or TV. There, an F-Droid app was installed from start to finish through Android's own installer, which asks you each time ([details](docs/ANDROID.md)) |
| **Windows programs on Linux** | One program from winget has been installed and opened through Proton on Arch. Installers that are `.msi` files or archives are not handled yet |
| **Signing in to GOG** | Done for real by the maintainer: the sign-in, the list of what the account owns, and GOG's key kept in the keyring |
| **Installing GOG games you own** | Done for real on Arch with the maintainer's account: two games for Linux and one for Windows (through Proton) were fetched, checked, set up and started. All three are small and old. Updating one from the Library was tried the same way and worked. A larger one (570 MB, for Windows) was fetched, checked and set up, and Proton took it for the game the umu database says it is. A Windows game in three files (5 GB) and add-on content (a Linux one laid over its game, two Windows ones in their game's Proton setup) were fetched, checked and set up the same way; whether the games then show that content has not been looked at. On Windows and macOS, Crumpet Store fetches and checks the installer and opens it for you to follow; that has not been tried |
| **Achievements in GOG games** | Comet's own source was read, and the hand-over of the sign-in was tried with a stand-in for Comet. Galaxy's service was registered for real in a Proton prefix and started there. With the maintainer's account, DOOM 3: BFG Edition (for Windows, through Proton) started that service and stayed connected to Comet, and an achievement earned in it (finishing a DOOM II level) reached the account. It reached GOG only when the game was next started: Crumpet Store had ended Comet outright as the game closed, before Comet sent it. Crumpet Store now asks Comet to end instead, which has it send first: with DOOM 3, Comet then ended within a second of the game, but sending an achievement at that moment has not been watched yet. On Windows and macOS, where Crumpet Store does not start GOG games itself, nothing changes |
| **Telling GOG how long you play** | Done for real with the maintainer's account: DOOM 3: BFG Edition (for Windows, through Proton) was started from Crumpet Store and closed after three minutes, and GOG then said three minutes for it where it had none before. A longer session, still waiting to be told when Crumpet Store was closed before the game, reached GOG when Crumpet Store was next opened. Whether GOG counts the same time twice, if Crumpet Store is closed just after GOG took it, has not been tried |
| **Writing reviews** | Written and tested against stand-ins. Nobody has yet sent a real review |
| **iOS** | Could only ever browse, not install ([why](docs/DESIGN.md#ios)) |
| **System updates** | A real update of over a hundred packages was installed through the app on Arch. Finds updates correctly on Debian. On openSUSE Tumbleweed the one update waiting was installed for real inside a container, and Ubuntu's notice of a newer release was seen in one. Fedora's have not been installed through the app. Firmware updates were run against fwupd's own test device, never on real firmware |
| **TV** | Works with arrow keys, OK and Back. Used on a Linux TV with a physical remote by the project's owner, whose reports shaped the layout; not tried on other TVs or remotes |

Crumpet Store does not review apps itself. Some sources do (Flathub, Steam, the Mac App Store,
your distribution); a release page on GitHub and a torrent are checked by nobody.
Crumpet Store [says which is which](#know-what-you-are-installing) on every app's page, and
warns about test versions, abandoned projects and out-of-date packages, but an app is
only as trustworthy as whoever published it.

## Good to know

- **GitHub's limit.** Without signing in, GitHub allows 60 requests an hour for
  everyone on your network. Crumpet Store tells you when it runs out. Signing in to GitHub in
  Settings (you type a short code on GitHub's site) raises it to 5,000. Flathub and your distribution's packages have no such limit.
- **Where things go.** Downloaded files are saved in `Downloads/crumpet` in your home
  folder unless you choose another folder in Settings, where you can also have Crumpet Store
  ask each time. AppImages are then moved to `Applications` in your home folder;
  packages, Flatpaks and store apps go where your system puts them. Your settings and
  library are in Crumpet's folder (`~/.config/crumpet` on Linux;
  [the others](docs/DEVELOPMENT.md#where-crumpet-store-keeps-things)).
- **Your language.** Crumpet Store comes in English, Spanish, French, German, Portuguese,
  Italian, Russian, Chinese, Japanese, Korean, Hindi and Arabic. It starts in your
  system's language; Settings can change it. Flathub's apps are described in that
  language where their makers have translated them. The translations have not been
  checked by native speakers yet, and Arabic is not laid out right to left.
- **Reduce motion.** Settings can turn animations off.
- **Sounds.** A quiet tick or pop as you move about and press things. Settings can
  turn them off.
- **Your preferred kind of app.** Where an app comes more than one way on Linux
  (a Flatpak, an AppImage, a system package), Crumpet Store offers first what suits the
  system: its own packages on most, Flatpak on a read-only system such as Fedora
  Kinoite. Settings lets you choose which kind leads instead.
- **From a terminal.** `crumpet-fetch` can search, show, install, update your apps
  (`upgrade`) and the system (`system update`), and export your library to move it to
  another device. It is not among Crumpet Store's downloads: it is the command of
  [Crumpet Fetch](https://github.com/OnCrumpet/Crumpet-Fetch), the engine Crumpet Store
  is built on, and comes with
  [Fetch's own releases](https://github.com/OnCrumpet/Crumpet-Fetch/releases). The two
  share your library (one file, which both read and write) and a GitHub sign-in made
  in Crumpet Store, which the command uses too. It does not do
  everything the app does: signing in is in the app only, and the command keeps the
  few settings of its own apart from the store's.
- **Coming from Bilby.** Crumpet Store was called Bilby until 0.5.2. On Linux, Windows
  and macOS, Bilby's folders (settings and library, cache, downloads) are moved to
  Crumpet's the first time Crumpet Store starts. On Android, Crumpet Store is a new app
  beside Bilby, and nothing comes across from it.

## Learn more

| | |
|---|---|
| [How Crumpet Store compares](docs/COMPARISON.md) | Next to Komi Store, Obtainium, GNOME Software and others, and what it leaves out on purpose |
| [Design notes](docs/DESIGN.md) | How it decides what runs on your device, and every trade-off made along the way |
| [Building and testing](docs/DEVELOPMENT.md) | Run it from source, try it as another device, and work on it |
| [Contributing](CONTRIBUTING.md) | How to report a problem, fix one, or check a translation |
| [What changed](CHANGELOG.md) | Each release, newest first |
| [Security](SECURITY.md) | How to report a problem privately, and how the release files can be checked |
| [Crumpet Store on Android](docs/ANDROID.md) | What works there and how the package is built |
| [Your own sources](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/OWN-SOURCES.md) | Publish a list of apps on your own server |
| [Recipes](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/RECIPES.md) | Get an app from its maker's website, and share how |
| [Run recipes](https://github.com/OnCrumpet/Crumpet-Fetch/blob/main/docs/RUN-RECIPES.md) | What a Windows program needs in order to run on Linux, and how that is shared |

## Taking part

Crumpet Store is early and has one maintainer, and the most useful thing anyone can do is
try it on a real device and say what happened. Questions and ideas go in
[Discussions](https://github.com/OnCrumpet/Crumpet-Store/discussions); problems in
[Issues](https://github.com/OnCrumpet/Crumpet-Store/issues/new/choose). To change the code,
start with [CONTRIBUTING.md](CONTRIBUTING.md). Everyone taking part is expected to
follow the [code of conduct](CODE_OF_CONDUCT.md).

## How Crumpet Store is made

Most of Crumpet Store's code is written by an AI, Anthropic's Claude, working under the
maintainer's direction: the maintainer decides what Crumpet Store does and how it should
look and behave, reviews the work, and has it tried on real devices before it ships.
Each commit an AI wrote says so (`Co-Authored-By: Claude`), so the history shows who
did what.

In some countries, the United States among them, code without enough human
authorship is not protected by copyright. Crumpet Store's licence covers what is: its design,
the choices made in it, and the work as a whole. Using, sharing and changing Crumpet Store is
the same either way.

## Licence

Crumpet Store is free software under the [GNU General Public License, version 3](LICENSE)
(GPL-3.0-only). You may use, study, share and change it; if you share a changed
version, it must be under the same licence. It comes with no warranty.

That licence covers Crumpet Store itself. The apps it lists are not part of Crumpet Store and have
whatever licences their publishers chose, including paid and closed-source ones.

Why this licence: the interface toolkit, Slint, is used under GPLv3
([details](docs/DESIGN.md#10-ui-toolkit)).
