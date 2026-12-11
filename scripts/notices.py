#!/usr/bin/env python3
"""Put together the notices owed to everything Crumpet Store is built from.

    python3 scripts/notices.py OUT.md

Most of what Crumpet Store is made of is other people's code (some 700 crates, and the C
inside a few of them), under licences that ask for their notice to travel with every
copy: MIT, BSD, Apache-2.0, ISC and the like. And it carries lists other people made
(see Crumpet Fetch's data/SOURCES.md), some of which ask for credit. This writes one file
with all of it: each licence text the crates ship, once, with the crates under it,
then the credits for the lists (Crumpet Fetch's data/NOTICES.md).

Only what ships is listed: what Crumpet Store's programs depend on to run, not what builds
or tests them. A release puts the file beside each program and into the program
itself (see crates/app/build.rs); About opens it.

It needs nothing but cargo and Python: it reads `cargo metadata` and the licence
files in each crate's own folder.
"""

import json
import os
import re
import subprocess
import sys

from crates import folder

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# The programs a release carries.
SHIPPED = ["crumpet-store", "crumpet-store-signin"]
# Crumpet's own crates, whose licence is the one a release carries first.
OURS = ("crumpet-store", "crumpet-fetch")
# A crate's own files that hold its licence or what it owes others.
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)([-_.].*)?$", re.IGNORECASE)


def metadata():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT, check=True, capture_output=True,
        # Said, not left to the system: Windows would read it as its own old encoding,
        # and stop at the first author's name written with a letter that has none there.
        encoding="utf-8",
    ).stdout
    return json.loads(out)


def shipped(meta):
    """The packages the shipped programs need to run: their normal dependencies, for
    every system, followed all the way down."""
    by_id = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    start = [p["id"] for p in meta["packages"] if p["name"] in SHIPPED and p["source"] is None]
    seen, todo = set(), list(start)
    while todo:
        here = todo.pop()
        if here in seen:
            continue
        seen.add(here)
        for dep in nodes[here]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    # Crumpet Store's own crates, and Crumpet Fetch's (from its repository), are under
    # Crumpet Store's licence, which comes first in a release.
    return [by_id[i] for i in seen if by_id[i]["source"] is not None and not by_id[i]["name"].startswith(OURS)]


def texts_of(package):
    folder = os.path.dirname(package["manifest_path"])
    found = []
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if LICENCE_FILE.match(name) and os.path.isfile(path):
            with open(path, encoding="utf-8", errors="replace") as f:
                found.append((name, f.read().strip()))
    return found


# What Skia is called here, for each licence file kept for it (see the README beside
# them). A file that is there and not named here, or named here and not there, stops
# the script: a licence text left out by an oversight is the thing to prevent.
SKIA = [
    ("skia.txt", "Skia, which Crumpet Store draws with (and skcms, which is part of it)"),
    ("libpng.txt", "libpng, built into Skia"),
    ("libjpeg-turbo.txt", "libjpeg-turbo, built into Skia"),
    ("libjpeg-turbo-ijg.txt", "libjpeg-turbo: the Independent JPEG Group's own notes, which its licence points to"),
    ("zlib.txt", "zlib, built into Skia"),
    ("expat.txt", "Expat, built into Skia"),
    ("wuffs.txt", "Wuffs, built into Skia"),
    ("vulkan-memory-allocator.txt", "Vulkan Memory Allocator, built into Skia on Linux and Android"),
    ("d3d12-memory-allocator.txt", "D3D12 Memory Allocator, built into Skia on Windows"),
    ("spirv-cross.txt", "SPIRV-Cross, built into Skia on Windows"),
]


def inside_skia():
    """The licences of Skia and of what is built into it: not crates, so kept as files."""
    folder = os.path.join(ROOT, "packaging/licences/skia")
    kept = sorted(name for name in os.listdir(folder) if name.endswith(".txt"))
    named = sorted(name for name, _ in SKIA)
    if kept != named:
        sys.exit(f"packaging/licences/skia holds {kept}, and notices.py names {named}")
    parts = [
        "---",
        "",
        "Crumpet Store draws with Skia, which comes ready-made with other libraries built into",
        "it. These are their licences.",
        "",
    ]
    for name, what in SKIA:
        with open(os.path.join(folder, name), encoding="utf-8") as f:
            parts += ["**" + what + "**", "", "```text", f.read().strip(), "```", ""]
    return parts


def fonts():
    """The typeface drawn for Chinese, Japanese and Korean, a cut-down copy of which is
    inside every program: its licence asks to travel with it."""
    with open(os.path.join(ROOT, "crates/app/ui/fonts/NotoSansCJK-LICENSE.txt"), encoding="utf-8") as f:
        text = f.read().strip()
    return [
        "---",
        "",
        "**Noto Sans CJK** (a subset, for Chinese, Japanese and Korean text), under the SIL Open Font",
        "License 1.1:",
        "",
        "```text",
        text,
        "```",
        "",
    ]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    packages = sorted(shipped(metadata()), key=lambda p: (p["name"], p["version"]))
    # Each text once, with every crate that ships it.
    by_text = {}
    without = []
    for package in packages:
        named = f'{package["name"]} {package["version"]}'
        texts = texts_of(package)
        if not texts:
            # The licence named, and whose it is, as the crate itself says.
            authors = ", ".join(package.get("authors") or []) or "its authors"
            without.append((named, package.get("license") or "no licence stated", authors))
        for _, text in texts:
            by_text.setdefault(text, []).append(named)
    parts = [
        "# Third-party notices",
        "",
        "Crumpet Store is free software under the GNU General Public License, version 3 only (the",
        "`LICENSE` file beside this one), and comes with no warranty. It is built from the",
        "work of many others. Their licences ask for these notices to go with every copy.",
        "",
        f"{len(packages)} crates are part of Crumpet Store's programs. Each licence text they carry",
        "is given once, after the crates that carry it.",
        "",
    ]
    for text, crates in sorted(by_text.items(), key=lambda item: item[1][0]):
        parts += ["---", "", "**" + ", ".join(crates) + "**", "", "```text", text, "```", ""]
    if without:
        parts += [
            "---",
            "",
            "These carry no licence file of their own. Each is named with the licence its",
            "authors chose and with whom it is by, as the crate says; the standard text of",
            "each of those licences is among the texts above.",
            "",
        ]
        parts += [f"- {named}: {licence}, copyright {authors}" for named, licence, authors in without]
        parts += [""]
    parts += inside_skia()
    parts += fonts()
    with open(os.path.join(folder("crumpet-fetch"), "data/NOTICES.md"), encoding="utf-8") as f:
        parts += ["---", "", f.read().strip(), ""]
    # The same file on every system: Windows would end each line its own way.
    with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(parts))
    print(f"{sys.argv[1]}: {len(packages)} crates, {len(by_text)} licence texts, {len(without)} without a file")


if __name__ == "__main__":
    main()
