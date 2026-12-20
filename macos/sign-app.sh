#!/bin/sh
# Signs the Gestos.app compile-app.sh put in macos/target/staging.noindex, and puts it in place
# of macos/target/Gestos.app. A Gestos that was running quits first, and isn't opened again: the
# command to open the new one is printed instead.
#
# Usage: macos/sign-app.sh [identity]
#   identity  the signing identity, or - to sign it ad hoc. "Gestos Release Signing", the
#             certificate releases are signed with, when left out.
set -e

cd "$(dirname "$0")"
identity=${1:-Gestos Release Signing}
app=target/Gestos.app
built=target/staging.noindex/Gestos.app
# What the app put in place was signed from, and with which identity, to tell a build that's the
# same from one that isn't.
fingerprint_file=target/Gestos.app.fingerprint
if [ ! -d "$built" ]; then
    if [ -d "$app" ]; then
        echo "Nothing new to sign: $app is the last one compiled."
        exit 0
    fi
    echo "There's no app in $built to sign; compile-app.sh compiles it." >&2
    exit 1
fi
# Stops before signing when the certificate isn't in the keychain, instead of when codesign fails.
# The identity can be its name or, as the release workflow gives it, its SHA-1 hash.
has_certificate() {
    security find-certificate -c "$identity" >/dev/null 2>&1 ||
        security find-certificate -a -Z 2>/dev/null | grep -qix "SHA-1 hash: $identity"
}
if [ "$identity" != - ] && ! has_certificate; then
    echo "There's no \"$identity\" certificate in the keychain. make-release-certificate.sh says how to add it." >&2
    exit 1
fi
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$built/Contents/Info.plist")

# Without the build time, which changes with every compile: a build that's otherwise the same
# isn't new. With the entitlements, which change how it's signed.
fingerprint=$( { echo "$identity"; cat Gestos.entitlements; cd "$built" && find . -type f ! -path ./Contents/Info.plist | LC_ALL=C sort | xargs shasum; sed '/<key>GestosBuilt<\/key>/{N;d;}' Contents/Info.plist; } | shasum | cut -d ' ' -f 1)
if [ -d "$app" ] && [ "$(cat "$fingerprint_file" 2>/dev/null)" = "$fingerprint" ]; then
    rm -rf "$built"
    echo "Nothing new to sign: $app, version $version, is the same as the one compiled."
    exit 0
fi

# With the hardened runtime, so other programs can't load their code into Gestos and use its
# permissions, like Accessibility. Gestos.entitlements says what it may still do.
# The keychain sometimes refuses the first try with errSecInternalComponent, and not the next.
sign() {
    codesign --force --sign "$identity" --identifier io.github.deters.Gestos --timestamp=none \
        --options runtime --entitlements Gestos.entitlements "$built"
}
sign || { sleep 1; sign; }
codesign --verify --strict "$built"

# A Gestos running from the app quits before the app is replaced, and is waited for. So does one
# opened from the compiled one, as Spotlight can find that too.
running=$(pgrep -f "$PWD/target/(staging(.noindex)?/)?Gestos.app/Contents/MacOS/gestos" || true)
if [ -n "$running" ]; then
    # Asked by its process, not by its bundle ID: with the compiled copy beside it, the ID can
    # name that copy instead, which isn't running, and the one running is never asked.
    for pid in $running; do
        osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationWithProcessIdentifier($pid).terminate" >/dev/null 2>&1 || true
    done
    tries=0
    while kill -0 $running 2>/dev/null; do
        tries=$((tries + 1))
        # Quitting gives tiled windows their sizes back, which slow apps can take a while for.
        if [ $tries -gt 150 ]; then
            echo "Gestos didn't quit, so $app wasn't replaced; the new one is in $built." >&2
            exit 1
        fi
        sleep 0.1
    done
    echo "Quit the Gestos that was running."
fi
rm -rf "$app"
mv "$built" "$app"
echo "$fingerprint" > "$fingerprint_file"
echo "Signed and put in place $app, version $version. To run it:"
echo "open $PWD/$app"
