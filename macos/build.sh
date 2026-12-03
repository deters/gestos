#!/bin/sh
# Builds Gestos for macOS, signs it, puts it where Gestos is installed, in /Applications or
# ~/Applications, and starts it, replacing the one that's running.
#
# Usage: macos/build.sh
set -e

cd "$(dirname "$0")"
name="Gestos Local Signing"
# Where Gestos is installed already, so there's only one copy: macOS ties its permissions to it.
# The install script puts it in /Applications; this script used to put it in ~/Applications.
if [ -d /Applications/Gestos.app ]; then
    app=/Applications/Gestos.app
else
    app="$HOME/Applications/Gestos.app"
fi
built=target/Gestos.app

if ! security find-certificate -c "$name" >/dev/null 2>&1; then
    ./make-signing-identity.sh
fi

./build-app.sh "$name"

# Quits the one running, so the new one takes its place.
if pgrep -xq gestos; then
    osascript -e 'tell application id "io.github.deters.Gestos" to quit' >/dev/null 2>&1 || pkill -x gestos || true
    sleep 1
fi
mkdir -p "$(dirname "$app")"
rm -rf "$app"
cp -R "$built" "$app"
# The copy built here isn't left to be opened by mistake beside the one installed.
rm -rf "$built"
open "$app"
echo "Gestos is running from $app."
