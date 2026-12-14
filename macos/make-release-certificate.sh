#!/bin/sh
# Makes "Gestos Release Signing", the self-signed certificate releases are signed with, so macOS
# keeps Gestos's Accessibility permission from one release to the next: it keeps the permission
# with the certificate, where an ad hoc signature is new with every build.
#
# It's made once, and kept: a new certificate makes every Mac ask for the permission again, once.
# Whoever has it can sign an app macOS takes for Gestos, with Gestos's permissions, so it's kept
# only in the repository's secrets and somewhere safe, like a password manager.
#
# Usage: macos/make-release-certificate.sh [folder]
#   folder  where the certificate is written, as Gestos-Release-Signing.p12 with its password
#           beside it. ./gestos-release-certificate when left out.
#
# Then, as the repository's owner:
#   base64 -i Gestos-Release-Signing.p12 | gh secret set MACOS_SIGNING_CERTIFICATE -R deters/gestos
#   gh secret set MACOS_SIGNING_PASSWORD -R deters/gestos < password.txt
# To sign the builds made on this Mac with it too, so they share the permission with releases:
#   security import Gestos-Release-Signing.p12 -k ~/Library/Keychains/login.keychain-db -T /usr/bin/codesign
#   macos/build-app.sh "Gestos Release Signing"
set -e

name="Gestos Release Signing"
folder=${1:-gestos-release-certificate}
if [ -e "$folder/Gestos-Release-Signing.p12" ]; then
    echo "$folder/Gestos-Release-Signing.p12 is there already." >&2
    exit 1
fi
mkdir -p "$folder"
chmod 700 "$folder"

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

cat > "$dir/cert.conf" <<CONF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CONF

# For 20 years, as codesign won't sign with one that's run out, and a new one costs every Mac
# the permission once.
openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$dir/cert.conf" \
    -keyout "$dir/key.pem" -out "$dir/cert.pem" 2>/dev/null
password=$(openssl rand -hex 16)
# The keychain only imports a key with its certificate from a password-protected bundle, made the
# old way: it can't import what OpenSSL 3, as Homebrew installs it, makes by default.
legacy=
if openssl version | grep -q '^OpenSSL 3'; then
    legacy=-legacy
fi
openssl pkcs12 -export $legacy -inkey "$dir/key.pem" -in "$dir/cert.pem" -name "$name" \
    -out "$folder/Gestos-Release-Signing.p12" -passout "pass:$password"
umask 077
printf '%s\n' "$password" > "$folder/password.txt"
echo "Made \"$name\" in $folder. Put it in the repository's secrets as this script's top says,"
echo "and keep a copy somewhere safe: a new one costs every Mac its Accessibility permission once."
