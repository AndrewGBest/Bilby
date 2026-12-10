#!/bin/sh
# Make Crumpet Store's disk image for macOS: the app, its licence and notices, and a link to
# the Applications folder to drag it onto.
#
#   packaging/macos/build-dmg.sh <program> <version> <notices> <out.dmg>
#
#   <program>   the built `crumpet-store` for macOS
#   <version>   as in 0.3.1 (a leading "v" is dropped)
#   <notices>   THIRD-PARTY-NOTICES.md, from scripts/notices.py
#
# A release runs this, and so does CI on macOS on every push: a step that only a
# release runs is found broken only while a release is being made.
set -eu

[ $# -eq 4 ] || { sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
program=$1; version=${2#v}; notices=$3; out=$4
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app="$work/dmg/Crumpet Store.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$program" "$app/Contents/MacOS/crumpet-store"
sed "s/__VERSION__/$version/g" "$root/packaging/macos/Info.plist" > "$app/Contents/Info.plist"

# The icon in the sizes macOS asks for. An app without one still runs.
mkdir "$work/crumpet-store.iconset"
for size in 16 32 128 256; do
    sips -z $size $size "$root/packaging/crumpet-store.png" --out "$work/crumpet-store.iconset/icon_${size}x${size}.png" > /dev/null
    sips -z $((size * 2)) $((size * 2)) "$root/packaging/crumpet-store.png" \
        --out "$work/crumpet-store.iconset/icon_${size}x${size}@2x.png" > /dev/null
done
cp "$root/packaging/crumpet-store.png" "$work/crumpet-store.iconset/icon_512x512.png"
iconutil -c icns "$work/crumpet-store.iconset" -o "$app/Contents/Resources/crumpet-store.icns" || echo "no icon"

# Not signed by a registered developer; this marks it as whole, which Apple silicon
# requires before it will start anything.
codesign --force --deep -s - "$app"
cp "$root/LICENSE" "$notices" "$work/dmg/"
ln -s /Applications "$work/dmg/Applications"

# The image is made with room said outright. Left to work the size out for itself,
# hdiutil made one too small for the program once it grew, and stopped half way through
# copying it in: "create failed - No space left on device" (the image's, not the
# machine's). What is here, and a third again, and a little: the image is then packed
# down, so the room costs nothing in what is downloaded.
megabytes=$(du -sm "$work/dmg" | cut -f1)
room=$((megabytes * 4 / 3 + 32))
# hdiutil also fails now and then on a busy machine for no reason of the image's: tried
# three times.
tries=0
until hdiutil create -volname "Crumpet Store" -srcfolder "$work/dmg" -ov -format UDZO -size "${room}m" "$out"; do
    tries=$((tries + 1))
    [ "$tries" -lt 3 ] || { echo "hdiutil could not make the image" >&2; exit 1; }
    sleep 5
done
# It opens, and what was put in is there whole.
hdiutil verify "$out" > /dev/null
echo "$out: $(du -m "$out" | cut -f1) MB, from ${megabytes} MB"
