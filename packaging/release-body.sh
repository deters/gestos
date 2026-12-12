#!/bin/sh
# Writes a release page: the release notes, then which package to install on each system.
# Usage: release-body.sh <notes, as changelog.sh writes them> <folder with the packages> [--beta]
set -eu

notes=$1
packages=$2
install_options=${3:+ -s -- $3}

# The package in the folder whose name matches, or nothing if there's none.
find_package() {
	path=$(find "$packages" -name "$1" | sort | head -n 1)
	echo "${path##*/}"
}

row() {
	system=$1
	file=$2
	command=$3
	[ -n "$file" ] && printf '| %s | `%s` | `%s ./%s` |\n' "$system" "$file" "$command" "$file"
	return 0
}

# The release has its own title, so the notes' title is left out, and the changelog's kinds of
# change are headings as big as Install.
sed '1{/^# /d}' "$notes" | sed '/./,$!d' | sed 's/^### /## /'
echo
echo "## Install"
echo
echo '```bash'
echo "curl -fsSL https://github.com/deters/gestos/releases/latest/download/install.sh | sh$install_options"
echo '```'
echo
echo "Or download the package for your system and install it:"
echo
echo "| System | Package | Install with |"
echo "|---|---|---|"
row "Ubuntu, Debian" "$(find_package 'gestos_*_amd64.deb')" "sudo apt install"
# The version comes right after the name, which leaves out debug packages.
row "Fedora" "$(find_package 'gestos-[0-9]*.x86_64.rpm')" "sudo dnf install"
row "Fedora on ARM" "$(find_package 'gestos-[0-9]*.aarch64.rpm')" "sudo dnf install"
# Before 6.8.0 there was only an x86_64 package, named without it.
alpine=$(find_package 'gestos-*-x86_64.apk')
row "Alpine" "${alpine:-$(find_package 'gestos-*-r[0-9].apk')}" "doas apk add --allow-untrusted"
row "Alpine on ARM" "$(find_package 'gestos-*-aarch64.apk')" "doas apk add --allow-untrusted"
echo
mac=$(find_package 'Gestos-*-macos.zip')
if [ -n "$mac" ]; then
	# Until a release has the Mac app, the latest release's script doesn't install it, so a
	# beta's page gives its own.
	if [ -n "${3:-}" ]; then
		mac_script="https://github.com/deters/gestos/releases/download/beta/install.sh | sh$install_options"
	else
		mac_script="https://github.com/deters/gestos/releases/latest/download/install.sh | sh"
	fi
	echo "On a Mac with macOS 14 or later, install Gestos in Applications with:"
	echo
	echo '```bash'
	echo "curl -fsSL $mac_script"
	echo '```'
	echo
	echo "Or download \`$mac\`, open it, and move Gestos to Applications. Gestos isn't signed by Apple, so macOS refuses to open it the first time: then open System Settings, go to Privacy & Security, and click Open Anyway."
	echo
	echo "Gestos asks for Accessibility access, which it needs to draw gestures and tile windows. If it stops working after an update, turning it off and on in System Settings doesn't help: open Gestos's Settings and click Reset Permission and Open Settings, or remove Gestos from the Accessibility list with the − button and add it again."
	echo
fi
echo "On GNOME, log out and back in after installing, then turn on the Gestos extension in Settings."
