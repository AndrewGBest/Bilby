"""Where a crate Crumpet Store is built from keeps its files, as Cargo says.

Crumpet Fetch, the engine, is another repository: Cargo fetches it from a tag (or from
a folder beside this one, with a `[patch]` while working on both). Its words are shown
in Crumpet Store, so the scripts that gather them, and the notices and the font that
must cover them, read its files wherever Cargo put them.
"""

import functools
import json
import os
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


@functools.cache
def _packages():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1"], cwd=ROOT, check=True, capture_output=True,
        # Said, not left to the system: Windows would read it in its own old encoding and
        # stop at the first author's name with a letter that has none there.
        encoding="utf-8",
    ).stdout
    return {package["name"]: os.path.dirname(package["manifest_path"]) for package in json.loads(out)["packages"]}


def folder(name):
    """The folder holding crate `name`'s Cargo.toml."""
    return _packages()[name]
