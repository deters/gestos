#!/bin/sh
# Builds Gestos.app in macos/target, signed: compile-app.sh, then sign-app.sh.
#
# Usage: macos/build-app.sh [identity] [version]
#   identity  the signing identity, or - to sign it ad hoc. "Gestos Release Signing", the
#             certificate releases are signed with, when left out.
#   version   what Gestos shows as its version, like "9.2.0 beta 3". The crate's when left out.
# ARCHS="arm64 x86_64" builds it for both kinds of Mac, which takes rustup's targets for both.
set -e

cd "$(dirname "$0")"
./compile-app.sh "$2"
./sign-app.sh "$1"
