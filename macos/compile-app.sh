#!/bin/sh
# Compiles Gestos.app into macos/target/staging.noindex, unsigned. sign-app.sh signs it and puts
# it in place; build-app.sh does both.
#
# Usage: macos/compile-app.sh [version]
#   version   what Gestos shows as its version, like "9.2.0 beta 3". The crate's when left out.
# ARCHS="arm64 x86_64" builds it for both kinds of Mac, which takes rustup's targets for both.
set -e

cd "$(dirname "$0")"
version=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)}
archs=${ARCHS:-$(uname -m)}
# Put together apart, as a Gestos running from the app loses its permissions once the app is
# replaced: macOS then refuses the events it sends, and a gesture under way never ends.
# Spotlight leaves out a folder named .noindex, so it doesn't offer this unsigned copy to open.
built=target/staging.noindex/Gestos.app
# Put together beside it first, and moved there once it's whole, so sign-app.sh never finds half
# an app.
building=target/staging.noindex/building/Gestos.app

# Homebrew's Rust is built for macOS 14, so that's the oldest Gestos runs on.
export MACOSX_DEPLOYMENT_TARGET=14.0

rm -rf "$building"
mkdir -p "$building/Contents/MacOS"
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
        -framework CoreGraphics -framework CoreFoundation -framework CoreAudio -framework IOKit -liconv -lobjc \
        -o "target/gestos-$arch"
    binaries="$binaries target/gestos-$arch"
done
# shellcheck disable=SC2086
lipo -create $binaries -output "$building/Contents/MacOS/gestos"
# The action templates, which Gestos reads from its Resources.
mkdir -p "$building/Contents/Resources/action-templates"
cp action-templates/*.yaml "$building/Contents/Resources/action-templates/"
# The app's icon, made from the Linux app's: without it, Finder, the Dock and Launchpad show a
# blank one. An iconset names each size as macOS wants it; 512 is the largest drawn.
iconset=target/staging.noindex/building/AppIcon.iconset
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    cp "../icons/gestos-$size.png" "$iconset/icon_${size}x${size}.png"
    if [ "$size" -lt 512 ]; then
        cp "../icons/gestos-$((size * 2)).png" "$iconset/icon_${size}x${size}@2x.png"
    fi
done
iconutil -c icns "$iconset" -o "$building/Contents/Resources/AppIcon.icns"
rm -rf "$iconset"
# The bundle's version is numbers only.
short=$(echo "$version" | sed 's/ .*//')
# When it was built, in seconds since 1970, so that a newer Gestos takes over from an older one
# running, as after compiling it again.
built_at=$(date +%s)
sed -e "s/@VERSION@/$short/g" -e "s/@BUILT@/$built_at/g" Info.plist > "$building/Contents/Info.plist"
rm -rf "$built"
mv "$building" "$built"
rmdir "$(dirname "$building")"

echo "Compiled $built, version $version, for $archs. sign-app.sh signs it and puts it in place."
