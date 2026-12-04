#!/usr/bin/env python3
"""The changes waiting for the next release: one file each in changelog.d/ (see its
README), joined into CHANGELOG.md when a version is released.

    python3 scripts/changelog.py                   print what is unreleased, newest first
    python3 scripts/changelog.py --check           is every file in shape? (CI)
    python3 scripts/changelog.py --release 0.3.0   move it all under "## 0.3.0 (today)"
"""
import datetime
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FOLDER = os.path.join(ROOT, "changelog.d")
CHANGELOG = os.path.join(ROOT, "CHANGELOG.md")
HEADING = "## Unreleased\n"


def added(path):
    """When the file was first committed (seconds since 1970); now, if it never was."""
    asked = subprocess.run(
        ["git", "log", "--diff-filter=A", "--follow", "--format=%ct", "--", path],
        cwd=ROOT, capture_output=True, text=True,
    )
    times = asked.stdout.split()
    return int(times[-1]) if times else int(datetime.datetime.now().timestamp())


def fragments():
    """(name, text) of each waiting change, newest first; ties by name."""
    names = [n for n in sorted(os.listdir(FOLDER)) if n.endswith(".md") and n != "README.md"]
    found = [(added(os.path.join(FOLDER, n)), n) for n in names]
    found.sort(key=lambda item: (-item[0], item[1]))
    return [(n, open(os.path.join(FOLDER, n), encoding="utf-8").read()) for _, n in found]


def problems():
    said = []
    for name in sorted(os.listdir(FOLDER)):
        if name == "README.md":
            continue
        if not re.fullmatch(r"[a-z0-9][a-z0-9-]*\.md", name):
            said.append(f"changelog.d/{name}: name it in small letters, digits and dashes, ending in .md")
            continue
        text = open(os.path.join(FOLDER, name), encoding="utf-8").read()
        lines = text.split("\n")
        if not text.strip():
            said.append(f"changelog.d/{name}: empty")
        elif not text.startswith("- "):
            said.append(f"changelog.d/{name}: start with \"- \", as the line will read in CHANGELOG.md")
        elif not text.endswith("\n") or text.endswith("\n\n"):
            said.append(f"changelog.d/{name}: end with one newline")
        elif any(line and not line.startswith(("- ", "  ")) for line in lines):
            said.append(f"changelog.d/{name}: each line starts a point (\"- \") or carries one on (two spaces)")
        elif any(line.startswith(("<<<<<<<", "=======", ">>>>>>>")) for line in lines):
            said.append(f"changelog.d/{name}: holds the marks of a conflict")
    return said


def unreleased():
    """The lines already under "Unreleased" in CHANGELOG.md, and where they are."""
    text = open(CHANGELOG, encoding="utf-8").read()
    start = text.index(HEADING) + len(HEADING)
    following = re.search(r"^## ", text[start:], re.M)
    end = start + following.start() if following else len(text)
    return text, start, end


def waiting():
    """Everything unreleased as it will read: the files, then what CHANGELOG.md holds."""
    text, start, end = unreleased()
    parts = [body.strip("\n") for _, body in fragments()]
    earlier = text[start:end].strip("\n")
    if earlier:
        parts.append(earlier)
    return "\n".join(parts)


def release(version):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        sys.exit(f"{version} is not a version like 0.3.0")
    said = problems()
    if said:
        sys.exit("\n".join(said))
    body = waiting()
    if not body:
        sys.exit("nothing is waiting to be released")
    text, start, end = unreleased()
    today = datetime.date.today().isoformat()
    text = text[:start] + f"\n## {version} ({today})\n\n{body}\n\n" + text[end:]
    with open(CHANGELOG, "w", encoding="utf-8") as out:
        out.write(text)
    for name, _ in fragments():
        os.remove(os.path.join(FOLDER, name))
    print(f"CHANGELOG.md has {version} ({today}); changelog.d is empty again.")


def main():
    args = sys.argv[1:]
    if args == ["--check"]:
        said = problems()
        print("\n".join(said) if said else "changelog.d is in shape")
        sys.exit(1 if said else 0)
    if len(args) == 2 and args[0] == "--release":
        return release(args[1])
    if args:
        sys.exit(__doc__)
    print(waiting() or "Nothing is waiting to be released.")


if __name__ == "__main__":
    main()
