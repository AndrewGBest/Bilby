#!/bin/sh
# Build crates/app/android/installer.dex from its Java source: the small part of the
# Android app that has to be Java (see crates/app/src/android.rs). Run it after
# changing the source, and commit the .dex, so that building Crumpet Store needs no Java.
#   ANDROID_HOME=~/Android/Sdk scripts/android-dex.sh
#   ANDROID_HOME=~/Android/Sdk scripts/android-dex.sh --check
#
# --check builds it aside and says whether the committed file is what the source makes,
# changing nothing. CI runs that: a .dex cannot be read, so nobody could otherwise tell
# that it is the source beside it. The same tools give the same bytes: Java 17 and
# build-tools 34.0.0 (a newer d8 may not; say BUILD_TOOLS=... to try one, and commit
# what it makes together with the new number here and in CI).
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
sdk=${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}
jar="$sdk/platforms/android-34/android.jar"
d8="$sdk/build-tools/${BUILD_TOOLS:-34.0.0}/d8"
[ -x "$d8" ] || { echo "No d8 at $d8: install build-tools ${BUILD_TOOLS:-34.0.0} with sdkmanager." >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/classes"
javac -source 8 -target 8 -nowarn -Xlint:-options -bootclasspath "$jar" -d "$work/classes" \
    "$root"/crates/app/android/java/io/github/andrewgbest/bilby/*.java
"$d8" --min-api 24 --lib "$jar" --output "$work" $(find "$work/classes" -name '*.class' | sort)
if [ "${1:-}" = "--check" ]; then
    if cmp -s "$work/classes.dex" "$root/crates/app/android/installer.dex"; then
        echo "crates/app/android/installer.dex is what its source makes."
    else
        echo "crates/app/android/installer.dex is NOT what its Java source makes with $(javac -version 2>&1) and $("$d8" --version | head -n 1)." >&2
        echo "Run scripts/android-dex.sh and commit the result, or look at who changed which." >&2
        exit 1
    fi
else
    cp "$work/classes.dex" "$root/crates/app/android/installer.dex"
    echo "Wrote crates/app/android/installer.dex"
fi
