#!/bin/sh
# Builds Gestos for macOS, signs it, puts it in ~/Applications and starts it, replacing the one
# that's running.
#
# Usage: macos/build.sh
set -e

cd "$(dirname "$0")"
name="Gestos Local Signing"
app="$HOME/Applications/Gestos.app"
built=target/Gestos.app

if ! security find-certificate -c "$name" >/dev/null 2>&1; then
    ./make-signing-identity.sh
fi

cargo build --release
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

rm -rf "$built"
mkdir -p "$built/Contents/MacOS"
cp target/release/gestos "$built/Contents/MacOS/gestos"
sed "s/@VERSION@/$version/g" Info.plist > "$built/Contents/Info.plist"
codesign --force --sign "$name" --identifier io.github.deters.Gestos --timestamp=none "$built"
codesign --verify --strict "$built"

# Quits the one running, so the new one takes its place.
if pgrep -xq gestos; then
    osascript -e 'tell application id "io.github.deters.Gestos" to quit' >/dev/null 2>&1 || pkill -x gestos || true
    sleep 1
fi
mkdir -p "$HOME/Applications"
rm -rf "$app"
cp -R "$built" "$app"
open "$app"
echo "Gestos is running from $app."
