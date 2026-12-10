#!/bin/sh
# Wrap the built program in an AppImage: one file that runs on any recent Linux.
#   build-appimage.sh <path to crumpet-store> <path to appimagetool> <output file> [runtime]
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
app="$dir/CrumpetStore.AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/512x512/apps"
cp "$binary" "$app/usr/bin/crumpet-store"
chmod 755 "$app/usr/bin/crumpet-store"
# The sign-in window, when it was built: crumpet-store looks for it beside itself.
if [ -f "$(dirname "$binary")/crumpet-fetch-signin" ]; then
  cp "$(dirname "$binary")/crumpet-fetch-signin" "$app/usr/bin/crumpet-fetch-signin"
  chmod 755 "$app/usr/bin/crumpet-fetch-signin"
fi
# Crumpet Store's licence, and the notices owed to what it is built from where a release
# made them (scripts/notices.py), where a system keeps such things.
mkdir -p "$app/usr/share/doc/crumpet-store"
cp "$here/../../LICENSE" "$app/usr/share/doc/crumpet-store/"
if [ -f "$here/../../THIRD-PARTY-NOTICES.md" ]; then
  cp "$here/../../THIRD-PARTY-NOTICES.md" "$app/usr/share/doc/crumpet-store/"
fi
cp "$here/io.github.oncrumpet.store.desktop" "$app/io.github.oncrumpet.store.desktop"
cp "$here/io.github.oncrumpet.store.desktop" "$app/usr/share/applications/io.github.oncrumpet.store.desktop"
cp "$here/../crumpet-store.png" "$app/io.github.oncrumpet.store.png"
cp "$here/../crumpet-store.png" "$app/usr/share/icons/hicolor/512x512/apps/io.github.oncrumpet.store.png"
ln -s io.github.oncrumpet.store.png "$app/.DirIcon"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
exec "$(dirname "$(readlink -f "$0")")/usr/bin/crumpet-store" "$@"
RUN
chmod 755 "$app/AppRun"
# The tool is itself an AppImage; unpacking it first works where FUSE is missing.
if [ -n "${4:-}" ]; then
  ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream --runtime-file "$4" "$app" "$out"
else
  ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream "$app" "$out"
fi
chmod 755 "$out"
