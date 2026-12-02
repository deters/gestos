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

# The Rust library does the work; the Swift app around it has the menu and the Settings window.
# Homebrew's Rust is built for macOS 14, so that's the oldest Gestos runs on.
export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --release
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

rm -rf "$built"
mkdir -p "$built/Contents/MacOS"
swiftc -O -swift-version 5 -parse-as-library -target "$(uname -m)-apple-macos14.0" \
    -import-objc-header include/gestos.h Sources/*.swift target/release/libgestos_macos.a \
    -framework AppKit -framework Carbon -framework JavaScriptCore -framework ApplicationServices \
    -framework CoreGraphics -framework CoreFoundation -liconv -lobjc \
    -o "$built/Contents/MacOS/gestos"
sed "s/@VERSION@/$version/g" Info.plist > "$built/Contents/Info.plist"
# The keychain sometimes refuses the first try with errSecInternalComponent, and not the next.
sign() { codesign --force --sign "$name" --identifier io.github.deters.Gestos --timestamp=none "$built"; }
sign || { sleep 1; sign; }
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
