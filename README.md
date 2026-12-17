# Gestos

Mouse gestures for Linux and macOS.

![A GNOME desktop with Gestos's list of gestures, a terminal, and a gesture's path drawn over Files](docs/screenshots/desktop-v10.png)

## Features

- **Works across systems:** one app for macOS and Linux, including GNOME, KDE, Sway, Hyprland and X11 desktops
- **Mouse gestures for system actions:** switch, close, maximize and tile windows, go back and forward, change tracks and more
- **Gestures per app:** customize what each gesture does in each app
- **Window tiling:** optional, on GNOME and macOS
- **Touchpad gestures:** on supported systems

![Settings on macOS: mouse and touchpad gestures, the gesture path and window tiling](docs/screenshots/preferences-macos-v10.png)

## Supported Systems

- Linux, on Wayland and X11: GNOME, KDE, Sway, Hyprland, XFCE, Cinnamon, MATE and other X11 desktops
- macOS 14 and later, on Macs with Apple silicon or Intel

![A Next Track gesture that works only in Rhythmbox](docs/screenshots/gesture-per-app-v10.png)

## Actions Supported

- The actions GNOME and KDE expose, such as moving windows, switching workspaces and media controls
- Window, workspace and media actions on the other desktops, such as "Close Window" and "Workspace Left"
- Opening an app, or switching to it if it's already open
- Opening a folder, such as Downloads or one you choose
- Actions inside apps, with a page for each app
- Keyboard shortcuts
- Typing text, line breaks and accents included
- Shell commands
- "Advanced Action": steps that chain apps, shortcuts, text, commands and pauses

![Searching for "maximize" lists GNOME's window actions to create a gesture for](docs/screenshots/search-actions-v10.png)

![An advanced action that opens Camera and presses R and T, drawn as an R with Super held](docs/screenshots/custom-action-v10.png)

## macOS

- "Touchpad Gestures": draw gestures with three or four fingers. "Four Fingers" can move or resize windows.
- Window actions, such as "Left Half", "Center" and "Move Window to Next Display"
- System actions, such as "Sleep" and "Brightness Up"
- Actions for Finder, such as "Copy Path" and "Open in Terminal"
- An "AppleScript" step in "Advanced Action"
- Window tiling, with "Automatic Tiling" and "Tiling Shortcut"

Gestos asks for Accessibility access, which it needs to draw gestures and tile windows.

## GNOME Gestos Extension

- The path shows on screen while you draw, as a "Line", "Fire" or "Magic Powder"
- Advanced window tiling that keeps windows from overlapping

## Install

### Linux

```bash
curl -fsSL https://github.com/deters/gestos/releases/latest/download/install.sh | sh
```

This installs the package for your system, or updates it, after checking it against the release's checksums. Add `-s -- --beta` after `sh` to install the beta, when there's one newer than the release. On a system Gestos wasn't tested on, like openSUSE, it asks before installing.

Or download the package for your system from the [releases page](https://github.com/deters/gestos/releases), then install it:

| System | Package | Install with |
|---|---|---|
| Ubuntu, Debian | `gestos_<version>_amd64.deb` | `sudo apt install ./gestos_*_amd64.deb` |
| Fedora | `gestos-<version>.x86_64.rpm` | `sudo dnf install ./gestos-*.x86_64.rpm` |
| Fedora on ARM | `gestos-<version>.aarch64.rpm` | `sudo dnf install ./gestos-*.aarch64.rpm` |
| Alpine | `gestos-<version>-x86_64.apk` | `doas apk add --allow-untrusted ./gestos-*-x86_64.apk` |
| Alpine on ARM | `gestos-<version>-aarch64.apk` | `doas apk add --allow-untrusted ./gestos-*-aarch64.apk` |

On GNOME, log out and back in after installing, then turn on the Gestos extension in Settings.

### macOS

Run the same command in Terminal:

```bash
curl -fsSL https://github.com/deters/gestos/releases/latest/download/install.sh | sh
```

It installs Gestos in Applications, or updates it, after checking it against the release's checksums, and opens it.

Or download `Gestos-<version>-macos.zip` from the [releases page](https://github.com/deters/gestos/releases), open it, and move Gestos to Applications. Gestos isn't signed by Apple, so macOS asks before it opens Gestos the first time: in System Settings, open Privacy & Security, then click "Open Anyway".

### From source

Install the dependencies:

```bash
# Fedora
sudo dnf install gtk4-devel libadwaita-devel meson ninja-build cargo gcc git

# Debian 13
sudo apt install libgtk-4-dev libadwaita-1-dev meson ninja-build cargo build-essential pkg-config git

# Alpine
apk add gtk4.0-dev libadwaita-dev meson cargo gcc musl-dev git
```

Ubuntu 24.04's Rust 1.75 is too old. Get 1.85 or newer from [rustup](https://rustup.rs).

Then build and install. The `master` branch is the development version, so the `git checkout` line switches to the latest stable release:

```bash
git clone https://github.com/deters/gestos.git
cd gestos
git checkout $(git describe --tags --abbrev=0 --match 'v[0-9]*')
meson setup build --buildtype=release
meson compile -C build
sudo meson install -C build
```

To build without the GNOME extension, add `-Dgnome_extension=false` to `meson setup`.

On a Mac with [Rust](https://rustup.rs) and Xcode's command line tools, `macos/build.sh` builds Gestos, signs it with a certificate it makes for that Mac, installs it in Applications and opens it.

Updating an older install? Run the install step again. It drops the Set-Group-ID bit `gestosd` used to have and starts the input service.

## Command Line

On Linux, `gestos` takes commands to control gestures from a terminal or a script, without opening the window:

```sh
gestos start    # turn gestures on, also at login
gestos stop     # turn gestures off, also at login
gestos status   # say whether gestures are on; exits with 0 when they are, 3 when not
gestos reload   # read your gestures and settings again
gestos quit     # close the Gestos window; gestures keep working
gestos open     # open the Gestos window, as gestos alone does
```

`enable` and `disable` are the same as `start` and `stop`. `gestos --help` lists them all.

## Troubleshooting

When you [report a bug](https://github.com/deters/gestos/issues), paste the debugging information in it. To copy it, click "Copy" next to "Debugging Information" in Settings, at the end of the sidebar, under "Troubleshooting". The button for "Report a Problem", under it, opens a new issue on GitHub. On Linux, you can also paste the output of `gestos --debug-info`.

On macOS, if gestures and tiling stop working after an update, click "Reset Permission and Open Settings" in Settings.

## Security

On Linux, mouse gestures need access to input devices, and that access normally lets a program read every key you type. Many gesture tools get it by adding you to the `input` group, which gives that access to every program you run. We didn't want that, so Gestos keeps it in one small system service, `gestos-input`, which runs as a user of its own, with no network, no access to your home folder and no files it can write. It passes your mouse on, sends only the path you draw, and never reads what you type: right after a gesture, it only checks which of Ctrl, Alt, Shift and Super are held.

Everything else runs as you, with no extra rights: `gestosd`, the background process that recognizes gestures and runs their actions, and `gestos`, the graphical interface, open only while it's on the screen. `gestos-input` only answers the user at the screen, and `gestosd` ignores gestures while the screen is locked, on desktops that report it.

On GNOME, apps can't draw over the screen, move other apps' windows, or see which app is in use or what you've selected in it, and GNOME offers no other way to ask. We wanted gestures that show their path, tile windows and act on the app in use, so we made the Gestos extension, which does these from inside GNOME Shell.

Programs you run yourself can still ask `gestos-input` to press keys, even in other apps' windows, as tools that type for you can. They could also ask the Gestos extension for what you've selected or copied. If that matters to you, turn the extension off in Extensions. Gestures still work without it, but without the path, tiling, gestures for one app, and the actions that use what you've selected or copied. On systems without systemd, like Alpine, `gestos-input` runs as its own user without the other limits.

## Development

`make` builds an unoptimized version in `build/`, and `sudo make install` installs it.

```bash
make
dbus-run-session -- cargo test
```

The tests use a private D-Bus session, and some are skipped without one.

### Faster rebuilds

Optional: `clang` and `mold` link much faster, and lighter debug info makes smaller binaries. Install both, then add this to `~/.cargo/config.toml`:

```toml
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]

[profile.dev]
debug = "line-tables-only"
```

Use your own target if it isn't `x86_64-unknown-linux-gnu` (`rustc -vV` prints it as `host`). The next build starts from scratch. The settings apply to all your Rust projects, and debuggers no longer see local variables, but panics still show file and line.

## History

Gestos used to be called MyGestures.

## License

GPL-2.0-or-later. See [COPYING](COPYING).
