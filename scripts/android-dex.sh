#!/bin/sh
# Build crates/app/android/installer.dex from its Java source: the small part of the
# Android app that has to be Java (see crates/app/src/android.rs). Run it after
# changing the source, and commit the .dex, so that building Bilby needs no Java.
#   ANDROID_HOME=~/Android/Sdk scripts/android-dex.sh
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
sdk=${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}
jar="$sdk/platforms/android-34/android.jar"
d8=$(ls "$sdk"/build-tools/*/d8 | tail -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
javac -source 8 -target 8 -nowarn -Xlint:-options -bootclasspath "$jar" -d "$work/classes" \
    "$root"/crates/app/android/java/io/github/andrewgbest/bilby/*.java
"$d8" --min-api 24 --lib "$jar" --output "$work" $(find "$work/classes" -name '*.class')
cp "$work/classes.dex" "$root/crates/app/android/installer.dex"
echo "Wrote crates/app/android/installer.dex"
