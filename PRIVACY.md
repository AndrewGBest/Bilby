# Privacy

Crumpet Store is an app store that runs entirely on your device. This is what that means for
what is known about you.

## What Crumpet Store's makers learn

Nothing. Crumpet Store has no server, no account and no tracking of its own, and sends
nothing to the people who make it: no usage figures, no crash reports, no device id.
There is nobody at Crumpet Store to ask for your data, because there is none.

That is how it is today. Three things are planned that would change it for those who
use them, and none exists yet:

- **An optional Crumpet Store account**, added in Settings like the sign-ins to GitHub, Steam
  or GOG, with extra features, some free and some paid. Whoever makes one tells Crumpet Store
  what the account needs; whoever does not tells it nothing.
- **Affiliate links.** Going to a store through one tells that store you came from
  Crumpet Store.
- **Sponsored apps**: apps their makers paid to have shown.

Affiliate links and sponsored apps can be switched off completely in Settings. Each of
the three will have its own switch there and will be described on this page, with
exactly what it sends and to whom, before it ships. With all of them off, and without
an account, Crumpet Store works as it does today and its makers learn nothing.

## What stays on your device

Everything is kept in Crumpet's folder on your device (`~/.config/crumpet` on Linux),
in files only you can read:

- **Crumpet Store's own settings and your recent searches**, in `store/settings.json`
  there.
- **Your library**, in `library.json`: the apps you installed, your favourites, the
  torrents you brought, the licences you accepted, and, if you signed in to Steam or
  GOG, the list of what you own there. Every Crumpet program on the device reads this
  one file, so the `crumpet-fetch` command sees the same library as the store.

Uninstalling Crumpet Store and removing that folder removes them. On a computer where
Bilby (as Crumpet Store was called until 0.5.2) was used, its folder is moved to
Crumpet's the first time Crumpet Store starts. On Android, Crumpet Store is a new app
and brings nothing across from Bilby.

Sign-ins (a GitHub sign-in, GOG's key to your account there, a Steam Web API key if you
chose to keep one, a torrent client's password, a Prowlarr or Jackett key) are
kept in your system's keyring where there is one: encrypted, opened by your login, and
not in Crumpet's own files, so not in a backup or a synced folder of them either. Where
no keyring answers, they are kept in files only you can read, in the same folder: the
GitHub sign-in, the torrent client's password and the Prowlarr or Jackett key in
`library.json`, GOG's key and the Steam key in `secrets.json`. Settings › Accounts
then says so and shows the keyrings your system can install. (On Android they are
always in those files, inside the app's own storage, which Android keeps from other
apps.) Signing out removes a sign-in from the keyring. Removing Crumpet
Store without signing out does not: what is left is listed under "Crumpet" in your
keyring's own app (as "GitHub sign-in", "GOG sign-in" and so on), where it can be
removed.

## Whom Crumpet Store talks to, for you

To find, install and update apps, Crumpet Store talks directly to the stores and sites they
come from, as a web browser would. Each of them sees your network address and what
was asked of it, and its own privacy policy applies. The
[README](README.md#your-privacy) lists every one, when, and what it learns; in short:

- the stores and sources switched on in Settings, when you search, open, install or
  update an app;
- the Internet Archive, with every search, unless switched off;
- ProtonDB, the ratings service GNOME and KDE use, and Cisco (once, for the trailer
  decoder), as described there;
- GitHub, for a language pack, the first time you ask for a review to be translated
  from or into a language: GitHub learns that a pack was fetched and for which two
  languages (the review itself is translated on your device and goes nowhere);
- GitHub Pages, when you sign in to a store on a TV with your phone: your phone
  opens a small page kept there for Crumpet Store. The page is sent nothing of yours; what
  it hands your TV is sealed with a key shown only in the code on your TV's screen;
- GOG's cloud, for a GOG game Crumpet Store runs through Proton that has cloud saves, when
  you have signed in to GOG: the game's saves are sent there after it ends and
  brought from there before it starts, as GOG's own app does. Nothing is deleted
  there or on your device, and before a save is replaced on either side a copy of
  it is kept on your device;
- Steam, with your own Steam Web API key, if you chose to keep one (Settings,
  Steam): about once a day, what your account owns and how long you have played
  each game. The key is kept where your sign-ins are kept: your system's keyring,
  or, where there is none, a file only you can read;
- the umu database (Open Wine Components), when a Windows game from your GOG library
  is installed or updated on Linux: asked, with GOG's number for the game, whether
  it knows that game;
- nobody, for three things that stay with you: a TV's page for typing on a phone is
  answered only on your own network, and never for a password; a list of your apps
  kept in a synced folder is a file there, readable by whoever can read that folder;
  and how long you have played your Steam games is read from the Steam app's own
  files on this device, with nothing asked of Steam;
- for a torrent, everyone else sharing it: they see your network address and which
  torrent you are fetching, in public;
- Steam and GOG, for the games of theirs among your favourites that you do not have
  yet: about every six hours while Crumpet Store is open, each is asked what those
  games cost now, so that you can be told when one goes on sale. The store learns
  which games (by its own numbers for them) and the country prices are asked for; no
  sign-in is sent with it;
- Steam, GOG and GitHub, only if you sign in to them, and only for what the README
  says.

## Reviews

A review written in Crumpet Store for an app the GNOME and KDE ratings service covers goes to
that service, with the name you chose and a random number made on your device. To have
your reviews removed, give the service that number (Settings › Privacy shows it), as
[its privacy page](https://odrs.gnome.org/privacy) describes. A review posted on Steam
or GOG is under your account there, and is removed there.

## Questions

Open an issue at https://github.com/OnCrumpet/Crumpet-Store/issues. For anything you would
rather not say in public, see [SECURITY.md](SECURITY.md).
