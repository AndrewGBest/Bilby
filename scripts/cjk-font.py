#!/usr/bin/env python3
"""Make the CJK font Crumpet Store carries again, cut down to the characters its text uses.

    scripts/cjk-font.py <folder with NotoSansCJKsc-Regular.otf and -Bold.otf>

The two fonts come from Noto CJK's release Sans2.004
(https://github.com/notofonts/noto-cjk, Sans/OTF/SimplifiedChinese/). Needs
fontTools (pip install fonttools). Run it when a translation into Chinese,
Japanese or Korean uses a character the font lacks (crates/app/tests/cjk_font.rs
says which).
"""
import glob
import os
import subprocess
import sys

from crates import folder

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "crates/app/ui/fonts")


def characters():
    """Every CJK character in Crumpet Store's own text, the whole of the CJK translations,
    and the Latin letters and punctuation drawn beside them."""
    found = set()
    files = glob.glob(os.path.join(ROOT, "crates/app/i18n/*.json"))
    files += glob.glob(os.path.join(ROOT, "crates/app/ui/*.slint"))
    files += glob.glob(os.path.join(ROOT, "crates/app/src/*.rs"))
    for crate in ("crumpet-fetch", "crumpet-fetch-accounts", "crumpet-fetch-install"):
        files += glob.glob(os.path.join(folder(crate), "src/**/*.rs"), recursive=True)
    # The countries, each under its own name ("日本", "대한민국").
    files += glob.glob(os.path.join(folder("crumpet-fetch"), "data/*.json"))
    for path in files:
        found |= {c for c in open(path, encoding="utf-8").read() if ord(c) >= 0x2E80}
    for code in ["zh", "ja", "ko"]:
        found |= set(open(os.path.join(ROOT, f"crates/app/i18n/{code}.json"), encoding="utf-8").read())
    ranges = [(0x20, 0x7F), (0xA0, 0x180), (0x2010, 0x2040), (0x2190, 0x21A0), (0x2600, 0x2640),
              (0x3000, 0x3040), (0xFF00, 0xFFF0)]
    for start, end in ranges:
        found |= {chr(c) for c in range(start, end)}
    return "".join(sorted(c for c in found if ord(c) >= 0x20))


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    text = os.path.join(OUT, ".characters.txt")
    open(text, "w", encoding="utf-8").write(characters())
    try:
        for weight in ["Regular", "Bold"]:
            subprocess.run(
                ["pyftsubset", os.path.join(sys.argv[1], f"NotoSansCJKsc-{weight}.otf"), f"--text-file={text}",
                 f"--output-file={os.path.join(OUT, f'NotoSansCJK-{weight}-subset.otf')}",
                 "--layout-features=*", "--no-hinting"],
                check=True,
            )
    finally:
        os.remove(text)


if __name__ == "__main__":
    main()
