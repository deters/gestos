#!/bin/sh
# Builds Gestos.app in macos/target, signed.
#
# Usage: macos/build-app.sh [identity] [version]
#   identity  the signing identity, or - to sign it ad hoc, as a release is. "Gestos Local
#             Signing" when left out.
#   version   what Gestos shows as its version, like "9.2.0 beta 3". The crate's when left out.
# ARCHS="arm64 x86_64" builds it for both kinds of Mac, which takes rustup's targets for both.
set -e

cd "$(dirname "$0")"
identity=${1:-Gestos Local Signing}
version=${2:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}
archs=${ARCHS:-$(uname -m)}
app=target/Gestos.app
# Put together apart, as a Gestos running from the app loses its permissions once the app is
# replaced: macOS then refuses the events it sends, and a gesture under way never ends.
built=target/staging/Gestos.app

# Homebrew's Rust is built for macOS 14, so that's the oldest Gestos runs on.
export MACOSX_DEPLOYMENT_TARGET=14.0

rm -rf "$built"
mkdir -p "$built/Contents/MacOS"
binaries=""
for arch in $archs; do
    case $arch in
        arm64) rust_target=aarch64-apple-darwin ;;
        x86_64) rust_target=x86_64-apple-darwin ;;
        *) echo "Gestos isn't built for $arch." >&2; exit 1 ;;
    esac
    # The Rust library does the work; the Swift app around it has the windows and the menu.
    if [ "$arch" = "$(uname -m)" ] && [ -z "$ARCHS" ]; then
        cargo build --release
        library=target/release/libgestos_macos.a
    else
        cargo build --release --target "$rust_target"
        library=target/$rust_target/release/libgestos_macos.a
    fi
    swiftc -O -swift-version 5 -parse-as-library -target "$arch-apple-macos14.0" \
        -import-objc-header include/gestos.h Sources/*.swift "$library" \
        -framework AppKit -framework Carbon -framework JavaScriptCore -framework ApplicationServices \
        -framework CoreGraphics -framework CoreFoundation -framework CoreAudio -framework IOKit -framework Security -liconv -lobjc \
        -o "target/gestos-$arch"
    binaries="$binaries target/gestos-$arch"
done
# shellcheck disable=SC2086
lipo -create $binaries -output "$built/Contents/MacOS/gestos"
# The action templates, which Gestos reads from its Resources.
mkdir -p "$built/Contents/Resources/action-templates"
cp action-templates/*.yaml "$built/Contents/Resources/action-templates/"
# The bundle's version is numbers only.
short=$(echo "$version" | sed 's/ .*//')
sed -e "s/@VERSION@/$short/g" Info.plist > "$built/Contents/Info.plist"

# The keychain sometimes refuses the first try with errSecInternalComponent, and not the next.
sign() { codesign --force --sign "$identity" --identifier io.github.deters.Gestos --timestamp=none "$built"; }
sign || { sleep 1; sign; }
codesign --verify --strict "$built"

# A Gestos running from the app quits before the app is replaced, and is waited for.
running=$(pgrep -f "$PWD/$app/Contents/MacOS/gestos" || true)
if [ -n "$running" ]; then
    osascript -e 'quit app id "io.github.deters.Gestos"' >/dev/null 2>&1 || true
    tries=0
    while kill -0 $running 2>/dev/null; do
        tries=$((tries + 1))
        if [ $tries -gt 50 ]; then
            echo "Gestos didn't quit, so $app wasn't replaced; the new one is in $built." >&2
            exit 1
        fi
        sleep 0.1
    done
    echo "Quit the Gestos running from $app."
fi
rm -rf "$app"
mv "$built" "$app"
echo "Built $app, version $version, for $archs."
if [ -n "$running" ]; then
    open "$app"
    echo "Opened it again."
fi
