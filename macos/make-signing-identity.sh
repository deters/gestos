#!/bin/sh
# Makes "Gestos Local Signing", a self-signed certificate for signing the Gestos builds made on
# this Mac, and puts it in your login keychain. macOS ties permissions like Accessibility to how
# an app is signed, so with the same certificate for every build, they're granted only once.
# It's only for this Mac: other Macs don't trust it, and releases need an Apple Developer ID.
#
# Runs openssl and security, as making a certificate once has no simpler way from a script.
set -e

name="Gestos Local Signing"
if security find-certificate -c "$name" >/dev/null 2>&1; then
    echo "\"$name\" is in your keychain already."
    exit 0
fi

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

openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config "$dir/cert.conf" \
    -keyout "$dir/key.pem" -out "$dir/cert.pem" 2>/dev/null
# The keychain only imports a key with its certificate from a password-protected bundle.
password=$(openssl rand -hex 16)
openssl pkcs12 -export -inkey "$dir/key.pem" -in "$dir/cert.pem" -name "$name" \
    -out "$dir/identity.p12" -passout "pass:$password"
# Only codesign may use the key, without asking each time.
security import "$dir/identity.p12" -k "$HOME/Library/Keychains/login.keychain-db" \
    -P "$password" -T /usr/bin/codesign >/dev/null
echo "Made \"$name\" in your login keychain."
