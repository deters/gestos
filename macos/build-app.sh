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
built=target/Gestos.app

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
        -framework CoreGraphics -framework CoreFoundation -framework Security -liconv -lobjc \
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
echo "Built $built, version $version, for $archs."
