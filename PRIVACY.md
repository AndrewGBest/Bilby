# Privacy

Bilby is an app store that runs entirely on your device. This is what that means for
what is known about you.

## What Bilby's makers learn

Nothing. Bilby has no server, no account and no tracking of its own, and sends
nothing to the people who make it: no usage figures, no crash reports, no device id.
There is nobody at Bilby to ask for your data, because there is none.

Features that use a server of Bilby's own may come later. Each will be optional, will
have its own switch in Settings, and will be described here before it ships; with it
switched off, Bilby works as it does today.

## What stays on your device

Your library, your settings, your search history and anything you signed in with are
kept in one file in Bilby's folder on your device, readable only by you. Uninstalling
Bilby and removing that folder removes them.

## Whom Bilby talks to, for you

To find, install and update apps, Bilby talks directly to the stores and sites they
come from, as a web browser would. Each of them sees your network address and what
was asked of it, and its own privacy policy applies. The
[README](README.md#your-privacy) lists every one, when, and what it learns; in short:

- the stores and sources switched on in Settings, when you search, open, install or
  update an app;
- the Internet Archive, with every search, unless switched off;
- ProtonDB, the ratings service GNOME and KDE use, and Cisco (once, for the trailer
  decoder), as described there;
- nobody, for two things that stay with you: a TV's page for typing on a phone is
  answered only on your own network, and never for a password; a list of your apps
  kept in a synced folder is a file there, readable by whoever can read that folder;
- for a torrent, everyone else sharing it: they see your network address and which
  torrent you are fetching, in public;
- Steam, GOG and GitHub, only if you sign in to them, and only for what the README
  says.

## Reviews

A review written in Bilby for an app the GNOME and KDE ratings service covers goes to
that service, with the name you chose and a random number made on your device. To have
your reviews removed, give the service that number (Settings › Privacy shows it), as
[its privacy page](https://odrs.gnome.org/privacy) describes. A review posted on Steam
or GOG is under your account there, and is removed there.

## Questions

Open an issue at https://github.com/AndrewGBest/Bilby/issues. For anything you would
rather not say in public, see [SECURITY.md](SECURITY.md).
