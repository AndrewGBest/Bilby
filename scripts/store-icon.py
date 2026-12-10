#!/usr/bin/env python3
"""Draw Crumpet Store's icon and TV banner from the Crumpet brand's rules.

    scripts/store-icon.py

The Crumpet Brand Guidelines (v0.1) and their icon sheet say how every Crumpet app
icon is made: a tile in the app's flavour, a portal in its centre, and one white
object coming out of it, passing under the portal's left edge and over its right.
This draws the Store's (Blueberry, a shopping cart carrying app tiles) the way the
sheet does: the object is measured, scaled to the room it has, and moved until about
7% of its ink is hidden behind the portal's left edge.

Writes packaging/crumpet-store.svg (the full square, for platforms that shape icons
themselves), packaging/crumpet-store.png (512 px, corners rounded at 22%, for
desktops, which do not), the interface's own logo (crates/app/ui/icons/logo.svg),
Android's launcher icon and its TV banner, and the README's banner (docs/social-preview.png,
from the Discover screenshot). Needs
rsvg-convert and ImageMagick (`magick`); the banner's words need the Rubik typeface
installed (Google Fonts, Open Font License).
"""

import math
import os
import subprocess
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "packaging")

# Blueberry, the Store's flavour: tile, portal (and the object's cut details), deep wall.
TILE, PORTAL, DEEP = "#4571c6", "#30539a", "#243e74"
WHITE = "#ffffff"
# The portal: centred, radius 20, on a 64-unit square.
CX, CY, R = 32.0, 32.0, 20.0
SAFE, MOST_HIGH, HIDDEN = 8.0, 48.0, 0.07


def cart(detail):
    """The shopping cart carrying two app tiles, as the sheet draws it at full size."""
    return (
        f'<rect x="22" y="11" width="12" height="12" rx="3.5" fill="{WHITE}"/>'
        f'<rect x="37" y="9" width="12" height="14" rx="3.5" fill="{WHITE}" transform="rotate(12 43 16)"/>'
        f'<path d="M2 17h7.5l4 8" fill="none" stroke="{WHITE}" stroke-width="3.8" stroke-linecap="round" stroke-linejoin="round"/>'
        f'<path d="M13 25H57Q61 25 60 29L56 44Q55 48 51 48H20Q16 48 15 44Z" fill="{WHITE}" stroke="{WHITE}" stroke-width="2" stroke-linejoin="round"/>'
        f'<circle cx="23" cy="56" r="4.4" fill="{WHITE}"/><circle cx="48" cy="56" r="4.4" fill="{WHITE}"/>'
        f'<path d="M21 34H55" stroke="{detail}" stroke-width="2.4" stroke-linecap="round"/>'
    )


# The cart's outline as a browser measures it (its shapes, not their strokes), with
# the sheet's 1.5 units around it. Worked out from the shapes above: the tipped tile's
# top corner is the highest point, the wheels the lowest.
X0, X1, Y0, Y1 = 2.0 - 1.5, 60.3 + 1.5, 7.9 - 1.5, 60.4 + 1.5


def placed(inner):
    """Where the object goes for an inner gap `inner` (how far its left end sits inside
    the portal's left edge): scaled to the room right of that, no taller than allowed."""
    width, height = X1 - X0, Y1 - Y0
    left = CX - R - inner
    k = min((64 - SAFE - left) / width, MOST_HIGH / height)
    return k, left - k * X0, CY - k * (Y0 + Y1) / 2


def object_alone(inner):
    k, tx, ty = placed(inner)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">'
        f'<g transform="translate({tx:.3f} {ty:.3f}) scale({k:.4f})">{cart("#000000")}</g></svg>'
    )


def hidden_share(inner, size=128):
    """How much of the object's ink is hidden behind the portal's left edge."""
    with tempfile.TemporaryDirectory() as work:
        svg, png = os.path.join(work, "o.svg"), os.path.join(work, "o.png")
        with open(svg, "w") as f:
            f.write(object_alone(inner).replace(WHITE, "#000000"))
        subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), svg, "-o", png], check=True)
        alpha = subprocess.run(
            ["magick", png, "-alpha", "extract", "-depth", "8", "gray:-"], check=True, capture_output=True
        ).stdout
    total = hidden = 0.0
    for i, a in enumerate(alpha):
        if not a:
            continue
        x, y = ((i % size) + 0.5) * 64 / size, ((i // size) + 0.5) * 64 / size
        total += a
        if x < CX and math.hypot(x - CX, y - CY) > R - 0.2:
            hidden += a
    return hidden / total


def solve():
    """The inner gap that hides about 7% of the object, as the sheet finds it."""
    lo, hi = -8.0, 16.0
    for _ in range(10):
        mid = (lo + hi) / 2
        if hidden_share(mid) < HIDDEN:
            lo = mid
        else:
            hi = mid
    return hi


def left_cover():
    """The tile's colour laid back over whatever of the object is left of the portal's
    centre line and outside it: the object goes behind the rim there. Within a square
    with 14-unit round corners, as the sheet's is."""
    box, radius = [], 14
    for x, y, start in [(64 - radius, radius, -90), (64 - radius, 64 - radius, 0), (radius, 64 - radius, 90), (radius, radius, 180)]:
        for i in range(9):
            a = math.radians(start + i * 90 / 8)
            box.append((x + radius * math.cos(a), y + radius * math.sin(a)))
    half = []
    for i, a in enumerate(box):
        b = box[(i + 1) % len(box)]
        sa, sb = a[0] - CX, b[0] - CX
        if sa <= 0:
            half.append(a)
        if (sa < 0 < sb) or (sb < 0 < sa):
            t = sa / (sa - sb)
            half.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
    r = R - 0.2
    points = "L".join(f"{x:.2f} {y:.2f}" for x, y in half)
    return (
        f'<path fill-rule="evenodd" d="M{points}ZM{CX} {CY + r}A{r} {r} 0 0 1 {CX} {CY - r}Z" fill="{TILE}"/>'
    )


def icon(inner, rounded):
    k, tx, ty = placed(inner)
    corner = f' rx="{64 * 0.22:.2f}"' if rounded else ""
    clip = '<clipPath id="tile"><rect width="64" height="64"' + corner + "/></clipPath>"
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">'
        f"<defs>{clip}</defs><g clip-path=\"url(#tile)\">"
        f'<rect width="64" height="64" fill="{TILE}"/>'
        # The portal: its deep wall, and the inside a little right and down of it.
        f'<circle cx="{CX}" cy="{CY}" r="{R}" fill="{DEEP}"/>'
        f'<circle cx="{CX + 2.4}" cy="{CY + 1.8}" r="{R - 2.9}" fill="{PORTAL}"/>'
        f'<g transform="translate({tx:.3f} {ty:.3f}) scale({k:.4f})">{cart(PORTAL)}</g>'
        f"{left_cover()}</g></svg>"
    )


def render(svg_text, path, width, height=None):
    with tempfile.NamedTemporaryFile("w", suffix=".svg", delete=False) as f:
        f.write(svg_text)
    subprocess.run(["rsvg-convert", "-w", str(width), "-h", str(height or width), f.name, "-o", path], check=True)
    os.unlink(f.name)


def banner(inner):
    """Android TV's banner (320 x 180): the icon and the app's name on crumb cream."""
    mark = icon(inner, True).replace('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">', "").replace("</svg>", "")
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180">'
        '<rect width="320" height="180" fill="#ffe3c8"/>'
        f'<g transform="translate(22 54) scale(1.125)">{mark}</g>'
        '<text x="110" y="99" font-family="Rubik" font-weight="700" font-size="25" '
        'letter-spacing="-0.75" fill="#2d2d2d">Crumpet Store</text></svg>'
    )


def social(inner):
    """The README's banner and GitHub's link preview (1280 x 640): the icon, the name
    and what the store is, beside the Discover page (docs/screenshots/desktop-discover.png,
    taken first)."""
    import base64

    shot = os.path.join(ROOT, "docs/screenshots/desktop-discover.png")
    with open(shot, "rb") as f:
        picture = base64.b64encode(f.read()).decode()
    mark = icon(inner, True).replace('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">', "").replace("</svg>", "")
    words = "".join(
        f'<text x="80" y="{y}" font-family="Rubik" font-weight="{w}" font-size="{size}" fill="{c}">{t}</text>'
        for y, w, size, c, t in [
            (310, 700, 44, "#eceef3", "One store for all your"),
            (362, 700, 44, "#eceef3", "software, wherever it"),
            (414, 700, 44, "#eceef3", "comes from."),
            (488, 400, 25, "#aab2c5", "Stores · packages · releases · torrents"),
            (524, 400, 25, "#aab2c5", "Tells you how safe each source is"),
            (560, 400, 25, "#aab2c5", "Linux · Windows · macOS · Android · TV"),
        ]
    )
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 1280 640">'
        '<defs><linearGradient id="sky" x1="0" y1="0" x2="1" y2="1">'
        '<stop offset="0" stop-color="#10131b"/><stop offset="1" stop-color="#1c2236"/></linearGradient>'
        '<clipPath id="shot"><rect x="600" y="110" width="760" height="496" rx="14"/></clipPath></defs>'
        '<rect width="1280" height="640" fill="url(#sky)"/>'
        f'<g transform="translate(80 132) scale(1.69)">{mark}</g>'
        '<text x="210" y="205" font-family="Rubik" font-weight="700" font-size="52" letter-spacing="-1.5" fill="#eceef3">Crumpet Store</text>'
        f"{words}"
        f'<image x="600" y="110" width="794" height="496" clip-path="url(#shot)" xlink:href="data:image/png;base64,{picture}"/>'
        '<rect x="600" y="110" width="760" height="496" rx="14" fill="none" stroke="#2e3447" stroke-width="2"/></svg>'
    )


def main():
    inner = solve()
    print(f"object starts {inner:.2f} units inside the portal; hidden {hidden_share(inner):.3f}")
    with open(os.path.join(OUT, "crumpet-store.svg"), "w") as f:
        f.write(icon(inner, False) + "\n")
    # The store's own logo, drawn by the interface itself (beside its name, and as the
    # window's icon): rounded, as a desktop shows an icon.
    with open(os.path.join(ROOT, "crates/app/ui/icons/logo.svg"), "w") as f:
        f.write(icon(inner, True) + "\n")
    render(icon(inner, True), os.path.join(OUT, "crumpet-store.png"), 512)
    render(icon(inner, True), os.path.join(OUT, "android/res/mipmap-xxxhdpi/ic_launcher.png"), 192)
    render(banner(inner), os.path.join(OUT, "android/res/drawable-xhdpi/banner.png"), 320, 180)
    render(social(inner), os.path.join(ROOT, "docs/social-preview.png"), 1280, 640)


if __name__ == "__main__":
    main()
