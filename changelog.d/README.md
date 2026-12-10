# Changes waiting for the next release

One small file per change that a person using Crumpet Store would notice, named after the
change (`pause-downloads.md`). Each holds the lines that will go into
[CHANGELOG.md](../CHANGELOG.md), written as they should read there:

```markdown
- A download can be paused and resumed, and one the network broke off carries on
  from where it stopped.
```

A file of its own, so that two changes made at the same time never touch the same
lines: with everyone adding to the top of one list, every pull request was in conflict
with every other.

- `python3 scripts/changelog.py` prints everything unreleased, newest first.
- `python3 scripts/changelog.py --check` says whether each file is in shape (CI runs it).
- `python3 scripts/changelog.py --release 0.3.0` moves them all into `CHANGELOG.md`
  under that version and today's date, and removes the files. The release does this.
