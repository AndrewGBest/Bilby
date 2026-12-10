# Where the bundled lists come from

| File | What it is | From | Licence |
|---|---|---|---|
| `index.json` | The starter apps on the home page | Written for Crumpet Store | GPL-3.0-only, with Crumpet Store |
| `essentials.json` | The sixty or so apps and websites nearly everyone expects, with the ids each goes by at every source | Written for Crumpet Store; every id checked to exist | GPL-3.0-only, with Crumpet Store |
| `related.json` | Apps that are different ways to use one service | Written for Crumpet Store; every id checked to exist | GPL-3.0-only, with Crumpet Store |
| `web.json` | About ninety well-known websites, with names and what each is for | Written for Crumpet Store; every address checked to answer | GPL-3.0-only, with Crumpet Store |
| `web-top.txt` | Hosts among the 1,000 most visited by Chrome's users | The Chrome UX Report, through [zakird/crux-top-lists](https://github.com/zakird/crux-top-lists); tidied (see the file's first line) | CC BY 4.0: "CrUX datasets by Google are licensed under a Creative Commons Attribution 4.0 International License" ([Google](https://developer.chrome.com/docs/crux/methodology), read 2026-12-02) |
| `adult-hosts.txt.gz` | Addresses of websites for adults | The "porn" extension of [StevenBlack/hosts](https://github.com/StevenBlack/hosts) (MIT), which merges lists by Sinfonietta, BigDargon and Clefspeare13 (MIT) and by Tiuxo and brijrajparmar27 (CC BY 4.0). Leading `www.` removed, sorted, compressed | MIT and CC BY 4.0, as above |
| `gambling-hosts.txt.gz` | Addresses of gambling sites | The "gambling" extension of [StevenBlack/hosts](https://github.com/StevenBlack/hosts), from lists by BigDargon and Sinfonietta | MIT |
| `piracy-hosts.txt.gz` | Addresses of sites known for piracy | [The Block List Project](https://github.com/blocklistproject/Lists)'s piracy list. Short: it misses a good deal | MIT by the list's own header (the repository is marked Unlicense) |
| `anticheat.json` | Games whose anti-cheat keeps them from running through Proton, by players' reports: those marked "Denied" (turned away by their makers) or "Broken", without a version made for Linux. Name, status, anti-cheat, Steam number and a link only | [AreWeAntiCheatYet](https://github.com/AreWeAntiCheatYet/AreWeAntiCheatYet)'s `games.json`, fetched 2026-12-01 and cut down. Crumpet Store fetches the whole list again once a day (`anticheat::load`) | MIT |

All fetched 2026-11-21. `web-top.txt` and `adult-hosts.txt.gz` go stale and want
refreshing now and then; nothing in Crumpet Store fetches them at run time.

The credits these licences ask for are in [NOTICES.md](NOTICES.md), which goes into
every release with the notices for the code ().
