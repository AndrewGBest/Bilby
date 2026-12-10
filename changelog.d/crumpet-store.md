- Bilby is now Crumpet Store, part of Crumpet, under github.com/OnCrumpet. It has
  the Crumpet Store icon (Blueberry, a cart of apps coming out of a portal) and a
  Blueberry accent. Its home is github.com/OnCrumpet/Crumpet-Store; GitHub sends Bilby's
  old addresses there.
- Your library, favourites, settings, cache and downloads come with you: on a
  computer, Bilby's folders are moved to Crumpet's the first time Crumpet Store
  starts (`~/.config/crumpet`, `~/.cache/crumpet`, `~/Downloads/crumpet`, and the
  same on Windows and macOS), and your sign-ins move in the system's keyring the
  first time each is used. Bilby's app-menu entry gives way to Crumpet Store's.
- On Android, Crumpet Store is a new app beside Bilby: in Settings, under About,
  "Paste from Bilby" takes what Bilby 0.5.1 copied (library, favourites and
  settings). Sign in again where you were signed in; then Bilby can be removed.
- What finds and installs software is now Crumpet Fetch, a project of its own
  (github.com/OnCrumpet/Crumpet-Fetch) that anyone can build another client on. Its
  command-line tool, once `bilby-cli`, is `crumpet-fetch` and comes with Fetch's
  releases rather than Crumpet Store's.
- Updates are only taken when built by github.com/OnCrumpet/Crumpet-Store's own release
  process.
