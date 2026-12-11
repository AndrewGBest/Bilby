# Security

Crumpet Store downloads programs and hands them to the system to install, so mistakes here
matter. Reports are welcome and taken seriously.

## Reporting a problem

**Please do not open a public issue.** Use GitHub's private reporting instead:

1. Go to the repository's [Security tab](https://github.com/OnCrumpet/Crumpet-Store/security).
2. Choose **Report a vulnerability**.
3. Say what you found, how to reproduce it, and which version and system you used.

A problem in the `crumpet-fetch` command, or in how software is found, chosen and
installed (the engine, [Crumpet Fetch](https://github.com/OnCrumpet/Crumpet-Fetch)),
can be reported the same way here or on
[Fetch's own Security tab](https://github.com/OnCrumpet/Crumpet-Fetch/security): the
two have the same maintainer.

Only the maintainer sees the report. You can expect a first answer within a week.
Crumpet Store has one maintainer and no company behind it, so a fix may take longer than
that; you will be told what is planned and when, and credited in the release notes
unless you would rather not be.

## Which versions get fixes

Only the newest release. Crumpet Store tells you when a newer one is out, on Linux
puts it in place itself, and every release replaces the one before it.

## What counts

Things we most want to hear about:

- Crumpet Store installing or running something other than what its page showed: a download
  that is not checked when a checksum was published, a file fetched from the
  internet over plain http without you having been asked, a way for one source to
  pass itself off as another.
- A source's answer (a name, a description, a link, a file name) making Crumpet Store run a
  command, write outside its own folders, or open an address that is not https
  (other than as said [below](#how-crumpet-store-is-built-to-be-safe)).
- Anything that sends information off the device beyond what the
  [README's privacy table](README.md#your-privacy) lists.
- A way round Family mode or the PIN without knowing the PIN.
- A sign-in (GitHub, Steam, GOG) keeping or exposing more than the README says.
- The release files themselves: a way to tamper with a build or its update.

Things that are not Crumpet Store's to fix:

- **An app in a source is malicious.** Crumpet Store lists what sources publish and does not
  review apps. Report it to the source (Flathub, GitHub, the AUR, ...). If Crumpet Store
  hid a warning the source gave, that *is* ours.
- A problem that needs someone who already controls the device or the person's
  account on it.

## If something of yours shows up in Crumpet Store

Crumpet Store hosts no apps, files or torrents. What it shows comes from the stores,
repositories and sites named on each page, and it is removed by asking them: each
page says where it comes from and links there. For anything from the Internet
Archive, the page says whose word its licence tag is, and has
a button to the Archive's own instructions for having an item removed.

## How Crumpet Store is built to be safe

The [design notes](docs/DESIGN.md#11-safety) describe the rules the code follows:
nothing runs as root inside Crumpet Store, downloads are checked against published
checksums, and file names from the network never become paths without being checked.

Everything on the internet is fetched over https. Plain http is used in two cases
only. Without asking, for an address on your own network: this computer, a private
or link-local address, a name with no dot in it (`nas`), or one ending in `.local`,
`.lan`, `.internal` or `.home.arpa`, which is how your own qBittorrent, Prowlarr or
list of apps is usually reached. And, for an address on the internet, only after
Crumpet Store has told you the download is not encrypted and you said yes for that
one address (a file to install, a torrent search plugin, a list of your own); that
holds until Crumpet Store is closed, and a list of your own added that way is read
over plain http again the next time. An https address that leads on to plain http is
treated the same.

On Linux, where Crumpet Store updates itself, it puts its own update in place only
when GitHub's signed record of the build says the file came out of this repository's
release workflow. On Windows, macOS and Android that check is not made by Crumpet
Store: the update is held to its published checksum, and you can check the record
yourself as below.

Every release file comes with a `SHA256SUMS` file and a signed record of where it was
built, which you can check with GitHub's tool:

```sh
gh attestation verify crumpet-store-v0.6.0-x86_64.AppImage --repo OnCrumpet/Crumpet-Store
```
