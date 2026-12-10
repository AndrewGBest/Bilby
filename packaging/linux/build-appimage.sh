#!/bin/sh
# Wrap the built program in an AppImage: one file that runs on any recent Linux.
#   build-appimage.sh <path to bilby> <path to appimagetool> <output file> [runtime]
#
# With a runtime (AppImage's type2-runtime), that is the one put at the head of the
# AppImage; without, appimagetool downloads whichever is newest as it builds.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
binary=$1
tool=$2
out=$3
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
app="$dir/Bilby.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/512x512/apps"
cp "$binary" "$app/usr/bin/bilby"
chmod 755 "$app/usr/bin/bilby"
# The sign-in window, when it was built: bilby looks for it beside itself.
if [ -f "$(dirname "$binary")/crumpet-fetch-signin" ]; then
  cp "$(dirname "$binary")/crumpet-fetch-signin" "$app/usr/bin/crumpet-fetch-signin"
  chmod 755 "$app/usr/bin/crumpet-fetch-signin"
fi
# Bilby's licence, and the notices owed to what it is built from where a release
# made them (scripts/notices.py), where a system keeps such things.
mkdir -p "$app/usr/share/doc/bilby"
cp "$here/../../LICENSE" "$app/usr/share/doc/bilby/"
if [ -f "$here/../../THIRD-PARTY-NOTICES.md" ]; then
  cp "$here/../../THIRD-PARTY-NOTICES.md" "$app/usr/share/doc/bilby/"
fi
cp "$here/bilby.desktop" "$app/bilby.desktop"
cp "$here/bilby.desktop" "$app/usr/share/applications/bilby.desktop"
cp "$here/../bilby.png" "$app/bilby.png"
cp "$here/../bilby.png" "$app/usr/share/icons/hicolor/512x512/apps/bilby.png"
ln -s bilby.png "$app/.DirIcon"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
exec "$(dirname "$(readlink -f "$0")")/usr/bin/bilby" "$@"
RUN
chmod 755 "$app/AppRun"
# The tool is itself an AppImage; unpacking it first works where FUSE is missing.
if [ -n "${4:-}" ]; then
  ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream --runtime-file "$4" "$app" "$out"
else
  ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream "$app" "$out"
fi
chmod 755 "$out"
