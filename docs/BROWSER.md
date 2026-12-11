# What Crumpet Store asks of Crumpet Browser

[Crumpet Browser](https://github.com/OnCrumpet/Crumpet-Browser) is a web browser made for a TV
remote, called Longboard until Crumpet Store 0.7. Crumpet Store uses it on a Linux TV for
three things, and this page is the agreement between the two programs. Released copies of Crumpet Store depend on it, so neither side
should change it without the other.

## Opening a website

A web app in Crumpet Store's library is a website. On a Linux TV, Crumpet Store starts Crumpet Browser on
its address; if Crumpet Browser is already running, the second copy passes the address to
the first, which comes to the front.

Crumpet Store recognises Crumpet Browser however it was installed, looked for in this
order: an AppImage (or the folder one was unpacked into) in `~/Applications` whose
name starts with `crumpet-browser`; its Flatpak, `io.github.oncrumpet.browser`; a
program called `crumpet-browser` on the `PATH`. A copy from when it was Longboard is
still found and used the same three ways (`longboard…`,
`io.github.andrewgbest.Longboard`, `longboard`). When there is none, Crumpet Store
installs it first (`find_tv_browser` in `install/browser.rs` of Crumpet Fetch's
install crate; `ensure_browser` in the app's `installing.rs`).

## Signing in to Steam

Crumpet Store can mark the games a person already owns on Steam. A remote cannot drive an
ordinary browser window, so on a TV the sign-in happens in Crumpet Browser, which hands the
list back in a file. The rules are in `steam_account.rs` of Crumpet Fetch's accounts
crate.

Crumpet Store starts Crumpet Browser like this:

```
crumpet-browser --hand-back=steam-library --hand-back-to=/absolute/path/steam.json --url=https://store.steampowered.com/login/?redir=&redir_ssl=1
```

The file is in a folder of Crumpet Store's cache that only this user can open. A
Flatpak is shut off from the person's files, so for the Flatpak the same is asked
through `flatpak run --filesystem=<that folder> io.github.oncrumpet.browser …`.

Crumpet Browser then:

1. Shows Steam's own sign-in page. The person signs in there. Neither program reads
   or types the password.
2. Asks the person whether to share the list of what they own with the program that
   opened it. The answer starts on "Do not share".
3. On a yes, writes one line to the file named by `--hand-back-to`, readable by this
   user only, whole or not at all (a `.part` file, then a rename):

   ```json
   {"steamid":"76561198000000001","owned":[440,570]}
   ```

   Crumpet Store also reads two more fields where they are there: `played` (rows of
   three numbers: a game, how long it was played, when last) and `wishlist` (game
   numbers). It refuses a line whose `steamid` is not a number or whose `owned` is
   not a list of numbers, and reads nothing else: no cookie and no key belongs in it.
4. On a no, an unanswered question or a failure, writes `{"declined":true}` so that
   Crumpet Store stops waiting.

Crumpet Store waits for the file for up to ten minutes (`await_hand_back`), keeps the
account's number and the list in the shared library file (`library.json`), and
deletes the hand-back file.

## Signing in to GOG

The same way, for GOG (`gog_account.rs` in the same crate):

```
crumpet-browser --hand-back=gog-sign-in --hand-back-to=/absolute/path/gog.json
```

Crumpet Browser shows GOG's own sign-in page, asks the person before handing anything
on, and then:

1. As soon as it has understood the request, makes an empty file beside the answer's
   place, `gog.json.asked`. A Crumpet Browser from before it knew this request never
   does; after 25 seconds without that file Crumpet Store stops waiting, says so, and
   opens its own sign-in window instead.
2. On a yes, writes one line with the one-time code GOG's sign-in page ends with:
   `{"code":"…"}`. Crumpet Store swaps the code for GOG's key to the account, which it
   keeps where sign-ins are kept.
3. On a no, writes `{"declined":true}`.

Crumpet Store removes both files once it has read the answer, when the person stops
waiting, and on signing out, so that a code handed back late is not left lying there.

`steam-library` and `gog-sign-in` are the only things that can be asked for. A
program cannot name an address, a page or a cookie for Crumpet Browser to hand back.

## What has been tried

Crumpet Store's half is tested against a stand-in, an invented Crumpet Browser
(`crates/app/tests/ui/`). [What Crumpet Browser's own tests cover, and what it writes
beyond the fields above, was not checked from here: its source was not at hand when
this page was last corrected.] Nobody has yet completed a real Steam or GOG sign-in
through the pair, and starting it under its new name, `crumpet-browser`, has not been
tried against a released Crumpet Browser.
