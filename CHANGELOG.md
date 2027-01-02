# Changelog

All notable changes to Gestos are written here, since it was written in Rust. Versions before
6.0.0 were released as MyGestures.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and Gestos follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- New action "Open Action Wheel": a gesture opens a wheel of up to eight actions around the pointer. Move the pointer toward an action and click the gesture button to run it.
- New page "Open Action Wheel", with seven wheels that come with Gestos, such as "Window Wheel" and "Media Wheel". "New Wheel" makes a wheel of your own. On macOS, the details of a wheel show its name, its gesture and its eight directions in one window, and you click a direction to choose its action. On Linux, "Edit Wheel" in the details of a wheel changes it. A slot that you change keeps your action when a new version of Gestos changes that wheel.
- New section "Action Wheels" in Settings. With "Selection Mode" set to "Swipe", an action runs when the pointer moves past the edge of the wheel. The edge has a different color where an action opens another wheel. "Swipe Timeout" sets how long the wheel then stays open. On macOS, the time starts again each time the pointer moves.
- Clicking an action now opens its details, with its gesture and what you can change, such as its name if you made it, the keys of a custom keyboard shortcut or the slots of an action wheel. If you can change only the gesture, "Draw Gesture" opens instead.
- New button "Clear Gesture" in the details of an action and in "Draw Gesture": deletes only the gesture, and you can undo it.
- Each action's row now ends with an arrow, as clicking it opens the details of the action. A row that makes something new, such as "New Wheel", ends with a plus instead. (Linux)
- In the details of an action that runs a script, such as "Translate", "Customize Steps" changes its steps for every gesture that uses it. "Restore Default" brings back the steps that Gestos has.
- Experimental: hold a key and move the mouse to change the volume or the screen brightness. The pointer does not move while you hold the key. To turn it on, add "key_slider: volume" or "key_slider: brightness" to gestos.yaml. The key is Caps Lock on Linux and Fn on macOS. To use other keys, add "key_slider_key", such as "key_slider_key: ctrl+alt".
- Experimental actions "Wheel Adjusts Volume" and "Wheel Adjusts Brightness": after the gesture, the mouse wheel changes the level and does not scroll. The wheel scrolls again 2.5 seconds after you last turn it, or when you click. The click does not reach the app.
- New step "Paste What Was Copied" in "Advanced Action". It waits until a copy in a step before it is ready.
- New step "Do a Gestos Action" in "Advanced Action", for actions such as "Lock Screen" or "Left Half".
- New window "Welcome to Gestos": the first time that Gestos opens, it says what Gestos does, with an animation of three gestures and their actions, then you choose the mouse button that draws, give the Accessibility permission, make a first gesture and try it. Nothing runs while you try it. While it is open, the main window of Gestos does not show. The main window opens when you finish, skip or close the welcome. The Help menu and "Welcome to Gestos" in Settings open the window again. (macOS)
- New tour of the Gestures window: after "Welcome to Gestos", the window dims and shows "Your Gestures", the actions and Settings, one at a time, and opens each of them. The actions open on the category of the gesture that you just made. The tour ends on "Your Gestures". "Show Tour" in Settings opens it again. (macOS)
- "Draw Gesture" shows the action in a card, with the three steps of drawing a gesture under it. The card is light or dark, as the appearance of macOS is. The area stays empty until you draw. In the welcome, the example shows the pointer drawing the shape in a smooth curve with a glowing trail. When "Reduce motion" is on in the Accessibility settings of macOS, the animations wait for you to click their play button. (macOS)
- "Draw Gesture" shows the action in a card, with the three steps of drawing a gesture under it, and the area stays empty until you draw. (Linux)
- New window "Welcome to Gestos": the first time that Gestos opens, it says what Gestos does, with an animation of three gestures and their actions, then you choose the mouse button that draws, pick an action, draw its gesture and try it. Nothing runs while you try it. The main window shows when you finish, skip or close the welcome, and a tour of its sidebar follows when you finish. "Welcome to Gestos" and "Tour of the Window" in Settings open them again. (Linux)
- When there are no gestures, "Your Gestures" shows three arrows drawn as a pencil sketch, with short notes, that point to where your gestures are listed, to the categories of actions where you make a gesture, and to Settings.
- New setting "Devices" in Settings: it shows which mice, touchpads and tablets draw gestures, and turns each one on or off. (Linux)

### Changed

- The steps of "Advanced Action" are now a numbered list, with one button, "Add Step…", for every kind of step. Click a value to change it, and drag a step to move it.
- "Draw Gesture" now darkens the whole screen instead of opening another window. It shows one instruction at a time, and shows a key only while you hold it or if the gesture uses it. "Set" appears after you draw.
- The scripts of the actions in "Advanced" are now much shorter, so they are easier to read and to change. Some of their messages are different, such as "Words: 3".
- "Make Images Half the Size" now puts "Small" at the start of the name, such as "Small Photo.png". (Linux)
- "Compress PDFs" now says how many PDFs it made smaller. It no longer shows their sizes. (Linux)
- "Run Command in Shell" can now have a name.
- "Custom Keyboard Shortcut", "Run Command in Shell" and "Advanced Action" no longer ask for a drawing. They add the new action to the list, and you can set its gesture there.
- The details of a custom keyboard shortcut, of "Run Command in Shell" and of "Advanced Action" now show everything in one window, as the details of an action wheel do. The name and the gesture are at the top, and the keys, the command or the steps are under them. Click the keys to record new ones. A new one opens this window, and Gestos keeps it when it has keys, a command or a step. (macOS)
- "Do a Gestos Action" in "Advanced Action" now chooses the action in a popover next to the step, as a direction of an action wheel does. (macOS)
- The row of a custom keyboard shortcut that has a name now also shows its keys, such as "New Note (Ctrl+Shift+P)", or "New Note (⇧⌘P)" on a Mac.
- "Set Shortcut" now says when another gesture or a standard shortcut already uses the keys. You can still use them.
- A new installation now starts with no gestures. Before, Gestos made nine gestures the first time it started on a Mac. On Linux, Gestos could copy gestures from a file that an older version left in a system folder. Gestures that you already have do not change.

### Fixed

- Gestures did not work in virtual machines that follow the pointer of the computer, such as those in UTM. (Linux)
- When a drawing was close to two or more gestures, the gesture that you chose did not run. (Linux, without the GNOME extension)
- When the window became too narrow for the sidebar, a different page could open. (Linux)
- When the menu bar hides by itself, it often did not show at the top of the screen while a window of Gestos was open. (macOS)

## [10.1.2] - 2026-12-17

### Fixed

- Gestos had a generic icon in its title bar, in the taskbar and in the window switcher. (KDE on Wayland)
- When GNOME, KDE or Sway did not answer, a mouse could stop running gestures until Gestos was started again. Now Gestos waits at most 2 seconds for the answer. (Linux)
- "Open Terminal" made the next actions of the same gesture wait until the terminal was closed. (Linux)
- "Look Up Selection" could wait forever when the app that has the selection did not answer. (X11, Wayland outside GNOME)
- On KDE, a gesture path could stay active in KWin after Gestos stopped while a gesture was drawn. (KDE)
- Two gestures that ran at the same time could find the wrong app in use, or press each other's shortcut. (GNOME, KDE)
- When the gestures file could not be read, such as after a typing error in it, the next change in the window deleted all gestures. Now the file is copied first, to a file in the same folder whose name ends in ".broken". (Linux)
- Opening Gestos again while it was open made a second window. Changes in one window then replaced the changes in the other. (Linux)
- The gesture path could be drawn two or more times after gestures were turned on again. (Linux)
- The buttons in "Mouse Gestures" in Settings froze the window for up to 2 seconds. (Linux)
- When a trackpad was connected again, or the Mac woke from sleep, during a gesture, the gesture path stayed on the screen and the pointer stayed hidden. A window being moved stayed held. (macOS)
- When macOS turned off the mouse listener during a gesture, the gesture path stayed on the screen and the next gesture could be lost. (macOS)

## [10.1.1] - 2026-12-17

### Fixed

- On Cinnamon, MATE and other X11 desktops, actions such as "Close Window" and "Workspace Left" failed with the message "This desktop can't run this action".

## [10.1.0] - 2026-12-14

### Added

- New option "Target App" in Settings: a gesture can act on the app under the pointer, not only on the active app. (GNOME, macOS)
- New category "Open Folder": a gesture can open a folder, such as Downloads or one you choose.
- New option "Never Minimize" in Settings: tiling does not minimize the windows of the apps in this list. (GNOME, macOS)
- New button "Open in Script Editor" for AppleScript steps. (macOS)
- Commands to control gestures from a terminal without opening the window: `gestos start`, `gestos stop`, `gestos status`, `gestos reload` and `gestos quit`. (Linux)
- The log now says when each Gestos process starts and ends, with its process ID and why, when the main window opens and closes, which input devices come and go and whether each is used for gestures and why, and which thread of "gestosd" listens to each mouse. The debugging information in Settings also says what each running Gestos process is for. (Linux)

### Changed

- Settings is now a page in the main window, at the end of the sidebar.
- "Disable Gestures In" is now in the section "Gestures" of Settings.
- "Four Fingers" now acts on the window under the pointer. (macOS)
- "Tile Automatically" is now the option "Automatic Tiling", with "Off" and "Tile Automatically". (GNOME, macOS)

### Removed

- The "Arrange" window actions. Gestures that use them still work. (macOS)
- The list "Common Shortcuts" on app pages. (macOS)

### Fixed

- Tiled windows now move next to a snapped window when it moves to the other side. (macOS)
- AppleScript steps can control other apps again. (macOS)
- Shortcuts that use the Fn key, such as "Fill", now press Fn. Make gestures for them again. (macOS)
- After an update, Gestos could lose its Accessibility access while System Settings still showed it as on, and turning it off and on did not help. Releases are now signed the same way each time, so Gestos keeps the access, and when macOS keeps it for an earlier build, Settings says so and offers "Reset Permission and Open Settings". (macOS)
- Gestos had no icon in Finder, the Dock and Launchpad. (macOS)
- Gestos's windows had no icon in the taskbar and the window switcher. (X11)
- Gestos ran several "gestosd" processes when a keyboard or another device also works as a mouse. Now one "gestosd" reads every mouse, and starting it again replaces the one running. (Linux)
- Tiled windows sometimes kept the size of their tile after Gestos quit or restarted after an update. Gestos then also took 3 seconds to quit. (macOS)
- Shortcuts with a number, such as Ctrl+1, did nothing when the number row is remapped to type other symbols. Gestos now presses the number on the keypad, which needs Num Lock on. (Linux)

### Security

- "Look Up Selection" no longer opens a mail for selected text that has "?" after the address, because some mail apps then attach files that the text names. (Linux)
- Gestos no longer copies the gestures of a file "gestos.yaml" from the folder where it starts. These gestures can run commands. (Linux)
- A new configuration file can only be read by you, because its commands can contain passwords.
- A gesture no longer runs when Gestos cannot check in time whether the screen is locked. (Linux)
- Other programs can no longer use Gestos to see which app is in use, open apps, close windows, or show the question that asks which gesture you meant. (GNOME)
- Messages about gestures, such as the output of a command, and the path of a gesture no longer show over the lock screen. (GNOME)
- Before you import gestures, the confirmation now also shows the AppleScripts that they run. (macOS)
- Other programs can no longer load their code into Gestos to use its permissions, such as Accessibility. (macOS)
- The debugging information no longer includes the text that commands print. (macOS)
- A mouse turned off with "xinput disable", or detached from the pointer with "xinput float", moved the pointer again while Gestos was on. Gestos now leaves such a mouse alone, and uses it again once it is turned back on. (X11)
- When a mouse was unplugged while drawing a gesture, the drawn path stayed on the screen. (Linux)

## [10.0.0] - 2026-12-06

### Added

- Gestos now runs on macOS 14 and later, with gestures, tiling and the Gestures window. (macOS)
- New option "Touchpad Gestures": draw gestures with three or four fingers. "Four Fingers" can move or resize windows. (macOS)
- New window actions, such as "Left Half", "Center" and "Move Window to Next Display", and system actions, such as "Sleep" and "Brightness Up". (macOS)
- New actions for Finder, such as "Copy Path" and "Open in Terminal", and a new step "AppleScript" in "Advanced Action". (macOS)
- New category "Actions inside Apps", with a page for each app.
- New page "Custom Apps": gestures for apps that Gestos recognizes by their windows, such as Steam games. (GNOME, KDE, Sway, Hyprland, X11)
- New list "Disable Gestures In": gestures do not run in these apps. (GNOME, KDE, Sway, Hyprland, X11)
- New styles for the gesture path: "Fire" and "Magic Powder". (GNOME)
- New option "Report a Problem" in Settings, in the section "Troubleshooting".
- New item "Delete Gesture" in the menu of a gesture.

### Changed

- The main window now has a sidebar, with "Your Gestures" and the categories.
- "Your Gestures" now groups gestures by category.
- Each action is now listed once, with the drawing of its gesture in its row.
- "Apps" is now called "Open App". Actions inside an app are now in "Actions inside Apps".
- A new gesture is now saved as soon as you draw it. Only "Run Command in Shell" and "Advanced Action" open the editor.
- "Draw Gesture" now shows the drawing, and says when it is very similar to another gesture.
- "Mouse Gestures" now has "Off". It replaces the buttons "Start" and "Stop", and the option "Start When I Log In".
- "Show Gesture Path" is now "Gesture Path", with "Off", "Line", "Fire" and "Magic Powder". (GNOME)
- "Debugging Information" now copies the report, to paste in an issue.
- Some names in Preferences changed, such as "Draw With", which is now "Mouse Gestures".
- The install script now also removes an old copy of Gestos in `/usr/local`.

### Removed

- Gestures can no longer be reordered by dragging.
- The option "Hide Gesture List in the Main Page". The sidebar replaces it.

### Fixed

- Every error message had the title "Failed to start Gestos daemon".
- The actions for selected files, such as "Compress to ZIP", did not work in Nemo.
- The drawing of a gesture sometimes ended in a dot, not an arrow.
- Exporting showed an error when no app could open text files.
- On some desktops, "Export…" and "Import…" could close as soon as they opened.
- Some category icons were missing with some icon themes.

## [9.1.3] - 2026-11-21

### Changed

- The install script now removes an old copy of Gestos in `~/.local`.

### Fixed

- The handle for reordering gestures did not show a hand pointer.

## [9.1.2] - 2026-11-21

### Changed

- The install script now warns about an old copy of Gestos in `~/.local`.

### Fixed

- On Fedora, gestures could stay off after installing or updating, with "the Gestos input service isn't running".

## [9.1.1] - 2026-11-21

### Fixed

- After an update, gestures could stay off, with "the Gestos input service isn't running".

## [9.1.0] - 2026-11-21

### Added

- New install script for Ubuntu, Debian, Fedora and Alpine: `curl -fsSL https://github.com/deters/gestos/releases/latest/download/install.sh | sh`. With `sh -s -- --beta`, it installs the beta.
- New option "Use Variables" in the step "Type" of "Advanced Action", with variables such as `{{selection}}` and `{{result}}`.

### Fixed

- Each restart of the gestures left a process running until you logged out. Thanks to @jatenlee (#29).

## [9.0.1] - 2026-11-19

### Fixed

- Gestures could stop working after the computer woke from sleep. Thanks to @jatenlee (#27).

## [9.0.0] - 2026-11-18

### Added

- New actions for selected files, such as "Convert to PDF" and "Compress to ZIP". Thanks to @Jopp-gh (#26).
- New actions for selected text, such as "Translate", "Search the Web" and "Show QR Code".
- New action "Copy Text from Screen": it copies the text in an area of the screen, also from images.
- New page "Actions" in Preferences: turn actions off, export them, or import your own.
- New steps "Copy" and "Result" in "Advanced Action".

### Changed

- The main page now shows your gestures above the categories.
- Category pages and app pages now open in the main window.
- A new gesture is now drawn first, and then the editor opens.
- Commands now open in a window of their own, with colors and room for several lines.
- A command that starts with a line such as `#!/usr/bin/python3` now runs with that program.
- When a command fails, its notification now shows the error message.

## [8.1.1] - 2026-11-17

### Changed

- Gestos now runs two background processes, not three. Thanks to @Jopp-gh (#23).

### Fixed

- After an update, gestures ran the old version until you logged out.
- A mouse connected after Gestos started did not draw gestures.
- Gestos did not start when no mouse was connected.
- Plugging in or unplugging a monitor while windows were tiled could crash GNOME.
- After a monitor change, the gesture path could show on the wrong screen. (KDE, X11)
- Cancelling a new "Shortcut" step left an empty step.

## [8.1.0] - 2026-11-16

### Added

- New option "Control Windows With the Middle Button": drag with the middle button to move a window, or scroll to resize it. (GNOME)
- New option "Allow Middle Click Paste", and actions that turn these two options on and off. (GNOME)
- "Advanced Action" can now run commands, and each app's page can make one for that app.
- New option "Use Variables": commands can use the copied files or text, or the selected text. Thanks to @Jopp-gh (#25).

### Changed

- Dragging a tiled window now moves only the windows in its way. (GNOME)
- "Import Configuration" now shows the commands of the gestures before it imports them.

## [8.0.1] - 2026-11-15

### Fixed

- On X11, gestures drawn while holding Ctrl, Alt, Shift or Super were saved without those keys. Thanks to @Jopp-gh (#21).

## [8.0.0] - 2026-11-15

### Added

- Actions are now in categories, such as "Windows" and "Sound and Media".
- New page for each app, with its gestures and its shortcuts.
- New panel that shows what a gesture ran, or why nothing ran. (GNOME, KDE, X11)
- The gesture path now also shows on KDE and X11. Thanks to @Jopp-gh (#18).
- New action "Look Up Selection".
- Gestures for one app now also work on Sway and Hyprland.

### Changed

- Gestures are now recognized by the directions you draw, so quick drawings are recognized more often. Thanks to @Jopp-gh (#24).
- Deleting a gesture no longer asks first, and you can undo it.
- The shortcut recorder now also records desktop shortcuts and modifier keys alone. Thanks to @Jopp-gh (#21).
- The gesture editor now shows how to draw the gesture.
- New keyboard shortcuts: Ctrl+W closes a window, Ctrl+Q quits, and Ctrl+? shows all shortcuts.

### Fixed

- GNOME's Extensions app showed the wrong version of the extension.
- Gestures for one app were slow when many apps were installed.

## [7.1.0] - 2026-11-10

### Changed

- Windows snapped to half the screen now stay there, and tiling puts the other windows next to them. (GNOME)

## [7.0.0] - 2026-11-10

### Added

- Tiling now also works on other monitors, and dialogs and videos stay on top. (GNOME)
- New option "Show Overview With Both Buttons": hold the right button and click the left one to see all windows. (GNOME, KDE)

### Changed

- Windows now get their own size back after tiling or maximizing, also after the app opens again. (GNOME)

### Fixed

- Tiling did not start on Ubuntu.
- Closing some windows could crash GNOME and log you out.
- Gestures and shortcuts did not work with swapped keys, such as Ctrl and Win. Thanks to @Jopp-gh (#18).

## [6.9.0] - 2026-11-09

### Added

- New actions "View Split on Left" and "View Split on Right": put a window on half the screen (GNOME).

### Fixed

- A tiled window that was maximized lagged behind the other windows.
- A tiled window moved to a side, a corner or another screen didn't stay there.
- A window shown on every workspace covered the tiled windows.
- Gestos had no icon in Ubuntu's app list.

## [6.8.1] - 2026-11-09

### Fixed

- Text typed by a gesture lost its dots, slashes and other symbols on systems where the keyboard layout isn't known, such as Alpine.

## [6.8.0] - 2026-11-09

### Added

- An Alpine package for ARM.

### Changed

- Only the actions of the desktop in use are offered now, and a gesture made for another desktop says which one it needs.

### Fixed

- On systems without systemd, when gestures can't start, Gestos now shows the command that starts them.
- When no app can open the bug report, Gestos now shows where it was saved and can copy it.

## [6.7.0] - 2026-11-09

### Added

- Now Gestos will also detect the app in use on KDE and X11, and allow gestures per app there. Thanks to @Jopp-gh (#18).

### Fixed

- Apps with the same name couldn't be told apart. Nemo and Nautilus, both called Files, now show as Files (Nemo) and Files (Nautilus).
- Newly installed apps only showed up after reopening Gestos.

## [6.6.1] - 2026-11-09

### Fixed

- A closed tiled window stayed on screen while the other windows moved into its place.

## [6.6.0] - 2026-11-09

### Added

- Support for GNOME 51.
- A gesture that can't run because the GNOME extension is off or outdated now says so.

### Changed

- Gestos now looks like GNOME's own apps, follows dark style, and has new About and Preferences windows.
- Bug reports now always include what Gestos did with the gestures.

## [6.5.0] - 2026-11-08

### Added

- New "Open" action for every installed app, which also brings the app to the front if it's open.
- New option "Show Gesture Path" in Preferences: draws each gesture on screen as you draw it (GNOME).
- New option "Draw With" in Preferences: draws gestures with the right, middle, back or forward button. Left-handed mice use the other side. Thanks to @Jopp-gh (#18).
- New option "Debugging Information" in Preferences: creates a report to attach to a bug report.

### Changed

- Gestos now only notifies when something goes wrong.
- Preferences is now grouped into sections.
- The gesture editor now names each step of a custom action.
- The drawing area in the gesture editor now keeps its size.

### Fixed

- Only the first mouse found could draw gestures.

## [6.4.1] - 2026-11-08

### Changed

- The steps of a custom action are now a list, with a button to add each kind of step.

### Fixed

- The buttons to add steps made the gesture editor wider.

## [6.4.0] - 2026-11-08

### Added

- Gestures limited to some apps (GNOME).
- The action "Custom Action" can now open an app, or bring it to the front, before its other steps.
- Each "Custom Action" now has a name, and a new one is named after what was searched for.

### Changed

- Renamed the action "Custom Keyboard Action" to "Custom Action", and "Run Command" to "Run Command in Shell".
- The gesture editor now shows the action first, then what triggers it.
- Starting and stopping gestures no longer shows a notification, unless it fails.

## [6.3.0] - 2026-11-07

### Added

- New action "Custom Keyboard Action": presses shortcuts, types text and waits, in the order you set. The text can have several lines and accented letters. It replaces "Custom Keyboard Shortcut".
- New option "Tile Automatically" in Preferences: tiles every workspace, new ones too (GNOME).
- Gestos now says when its GNOME extension is out of date, and how to update it.

### Changed

- Tiling now keeps windows at their own sizes, moving them just enough not to overlap (GNOME).
- Tiling now stays on until turned off, also after logging out (GNOME).
- On GNOME, the card that asks which gesture was meant now appears at the pointer, and the window keeps its focus.
- The actions "Run Command" and "Custom Keyboard Action" are now offered in every search.
- The shortcut recorder now also records Escape, Backspace, Tab and Enter.

### Fixed

- Gestos's own windows were tiled.
- Settings couldn't start gestures when they weren't running.

## [6.2.2] - 2026-11-04

### Fixed

- Windows of some apps overlapped their neighbors when tiled.
- Tiles could get too small to use. Up to 12 windows now fit, 4 across and 3 down.

## [6.2.1] - 2026-11-04

### Changed

- Moving a tiled window puts all windows back at their own sizes again, as before 6.2.0 (GNOME).

### Fixed

- Big windows overlapped when tiled. They're now laid out in a grid when they can't all shrink enough.

## [6.2.0] - 2026-11-03

### Changed

- Moving a tiled window now keeps the workspace tiled: the window takes a tile where it's left (GNOME).

## [6.1.3] - 2026-11-03

### Fixed

- GNOME crashed when a window on a second monitor closed while tiling.
- The action "Close Window" now offers to force quit a window that doesn't respond.

## [6.1.2] - 2026-11-03

### Fixed

- On GNOME, the action "Close Window" now closes windows like their close button does.
- On GNOME, shortcuts pressed by gestures now start sooner.
- The pointer could stutter on a busy desktop.

## [6.1.1] - 2026-11-02

### Fixed

- Tiled windows covered each other when an app couldn't shrink or resized itself.
- Tiles could get smaller than 100 pixels.
- Gaps of an odd number of pixels were off by one.
- Windows moved to a tiled workspace didn't get a tile.

## [6.1.0] - 2026-11-02

### Added

- New action "Toggle Tile Windows": fits a workspace's windows together without overlaps, and puts them back when used again (GNOME).
- New Gestos GNOME extension, needed for tiling. It comes with Gestos: after installing, log out and back in, then turn it on in Preferences.
- Tiled windows get their own size back before they're closed, so apps don't remember the tile's size (GNOME).

### Changed

- For packagers: the GNOME extension installs to `share/gnome-shell/extensions/gestos@deters.github.io` and needs `glib-compile-schemas` to build. `-Dgnome_extension=false` leaves it out.

### Fixed

- Gestos had no icon in GNOME's app list and dock.

## [6.0.0] - 2026-11-01

Renamed from MyGestures to Gestos. Gestures and settings carry over.

### Added

- Gestures that require Ctrl, Alt, Shift or Super to be held.
- New actions for standard shortcuts, such as "Copy" and "Zoom In".
- Creating gestures from the search box.
- A chooser for when a drawing matches several gestures.
- New option "Reduce Notifications": hides the notification of which gesture ran.
- Support for any keyboard layout.
- Gestures are now ignored while the screen is locked.
- A new icon and a smaller gesture editor, with Start and Stop in the header bar.

### Changed

- Gestos now reaches input devices through a system service, instead of being installed as Set-Group-ID. From source, run `sudo meson install -C build` or `sudo make install` again, or gestures won't start.
- Without systemd, the service needs elogind. On Alpine, start it with `rc-service gestos-input start`, and at every boot with `rc-update add gestos-input`. The Alpine package is experimental.
- Gestos no longer comes with gestures.
- Each gesture now has one action. Older configurations with several use the first.
- Opening Gestos now starts gestures, unless they were stopped.
- GNOME actions with no shortcut assigned now run, and sooner. If one sometimes does nothing, set `GESTOS_SHORTCUT_DELAY_MS` to `300`.
- Renamed the action "Keypress Shortcut" to "Custom Keyboard Shortcut".

### Removed

- Running as root: `sudo gestosd` no longer works.
- The need to be in the `input` group.

### Security

- What runs your gestures can no longer read what you type ([README](https://github.com/deters/gestos#security)).
- A configuration that other users can change is now refused.

## [4.2.2] - 2026-10-31

### Added

- Reordering gestures by dragging them.
- Searching for an action in the gesture editor.
- KDE's global shortcuts are now actions.
- New options "Import Configuration" and "Export Configuration" in Settings, and a way to load the default gestures.
- Keyboard navigation in every part of the window.

### Changed

- The main window now shows what each gesture does, with shortcuts as keycaps.

### Fixed

- Keys and clicks were sometimes not passed on, and gestures were sometimes not saved.

## [4.2.1] - 2026-06-11

### Fixed

- Fedora packages didn't build.

### Security

- MyGestures now fully drops the input group's rights it starts with.

## [4.2.0] - 2026-06-11

### Changed

- Code cleanup, with no visible changes.

## [4.1.11] - 2026-06-11

Rebuilt the packages, with no changes.

## [4.1.10] - 2026-06-11

### Added

- Dark style, following the desktop.
- Renaming gestures.
- An arrowhead at the end of a gesture's drawing, showing its direction.

### Changed

- MyGestures now starts through D-Bus, with or without systemd.
- The windows, lists and dialogs now follow GNOME's layout and colors, and shortcuts show as keycaps.
- Deleting a gesture moved to its editor.

### Removed

- The action "Mouse Click".

## [4.1.9] - 2026-06-10

### Added

- Errors that stop gestures from starting are now shown in the window, as text that can be copied.

### Fixed

- The uinput module didn't load at boot.

## [4.1.8] - 2026-06-10

### Fixed

- Debian packages weren't attached to the release.

## [4.1.7] - 2026-06-10

### Fixed

- Debian packages didn't build.

## [4.1.6] - 2026-06-10

### Fixed

- The Debian package didn't create the input group, and the Alpine package didn't build.

## [4.1.5] - 2026-06-10

Rebuilt the packages, with no changes.

## [4.1.4] - 2026-06-10

Rebuilt the packages, with no changes.

## [4.1.3] - 2026-06-10

### Fixed

- Alpine packages didn't build.

## [4.1.2] - 2026-06-10

### Fixed

- Packages didn't build on Debian, Fedora and Alpine.

## [4.1.1] - 2026-06-10

### Fixed

- Packages didn't build on Debian and Alpine.

## [4.1.0] - 2026-06-10

### Added

- A window for creating and editing gestures, with a shortcut recorder.
- GNOME's shortcuts are now actions.
- Support for XFCE.
- A warning when a gesture is too much like another.
- Packages for Debian and Ubuntu, Fedora and Alpine.

### Changed

- Rewritten in Rust, and built with Meson.
- Gestures are now recognized whatever their size or proportions.

[Unreleased]: https://github.com/deters/gestos/compare/v10.1.2...HEAD
[10.1.2]: https://github.com/deters/gestos/compare/v10.1.1...v10.1.2
[10.1.1]: https://github.com/deters/gestos/compare/v10.1.0...v10.1.1
[10.1.0]: https://github.com/deters/gestos/compare/v10.0.0...v10.1.0
[10.0.0]: https://github.com/deters/gestos/compare/v9.1.3...v10.0.0
[9.1.3]: https://github.com/deters/gestos/compare/v9.1.2...v9.1.3
[9.1.2]: https://github.com/deters/gestos/compare/v9.1.1...v9.1.2
[9.1.1]: https://github.com/deters/gestos/compare/v9.1.0...v9.1.1
[9.1.0]: https://github.com/deters/gestos/compare/v9.0.1...v9.1.0
[9.0.1]: https://github.com/deters/gestos/compare/v9.0.0...v9.0.1
[9.0.0]: https://github.com/deters/gestos/compare/v8.1.1...v9.0.0
[8.1.1]: https://github.com/deters/gestos/compare/v8.1.0...v8.1.1
[8.1.0]: https://github.com/deters/gestos/compare/v8.0.1...v8.1.0
[8.0.1]: https://github.com/deters/gestos/compare/v8.0.0...v8.0.1
[8.0.0]: https://github.com/deters/gestos/compare/v7.1.0...v8.0.0
[7.1.0]: https://github.com/deters/gestos/compare/v7.0.0...v7.1.0
[7.0.0]: https://github.com/deters/gestos/compare/v6.9.0...v7.0.0
[6.9.0]: https://github.com/deters/gestos/compare/v6.8.1...v6.9.0
[6.8.1]: https://github.com/deters/gestos/compare/v6.8.0...v6.8.1
[6.8.0]: https://github.com/deters/gestos/compare/v6.7.0...v6.8.0
[6.7.0]: https://github.com/deters/gestos/compare/v6.6.1...v6.7.0
[6.6.1]: https://github.com/deters/gestos/compare/v6.6.0...v6.6.1
[6.6.0]: https://github.com/deters/gestos/compare/v6.5.0...v6.6.0
[6.5.0]: https://github.com/deters/gestos/compare/v6.4.1...v6.5.0
[6.4.1]: https://github.com/deters/gestos/compare/v6.4.0...v6.4.1
[6.4.0]: https://github.com/deters/gestos/compare/v6.3.0...v6.4.0
[6.3.0]: https://github.com/deters/gestos/compare/v6.2.2...v6.3.0
[6.2.2]: https://github.com/deters/gestos/compare/v6.2.1...v6.2.2
[6.2.1]: https://github.com/deters/gestos/compare/v6.2.0...v6.2.1
[6.2.0]: https://github.com/deters/gestos/compare/v6.1.3...v6.2.0
[6.1.3]: https://github.com/deters/gestos/compare/v6.1.2...v6.1.3
[6.1.2]: https://github.com/deters/gestos/compare/v6.1.1...v6.1.2
[6.1.1]: https://github.com/deters/gestos/compare/v6.1.0...v6.1.1
[6.1.0]: https://github.com/deters/gestos/compare/v6.0.0...v6.1.0
[6.0.0]: https://github.com/deters/gestos/compare/v4.2.2...v6.0.0
[4.2.2]: https://github.com/deters/gestos/compare/v4.2.1...v4.2.2
[4.2.1]: https://github.com/deters/gestos/compare/v4.2.0...v4.2.1
[4.2.0]: https://github.com/deters/gestos/compare/v4.1.11...v4.2.0
[4.1.11]: https://github.com/deters/gestos/compare/v4.1.10...v4.1.11
[4.1.10]: https://github.com/deters/gestos/compare/v4.1.9...v4.1.10
[4.1.9]: https://github.com/deters/gestos/compare/v4.1.8...v4.1.9
[4.1.8]: https://github.com/deters/gestos/compare/v4.1.7...v4.1.8
[4.1.7]: https://github.com/deters/gestos/compare/v4.1.6...v4.1.7
[4.1.6]: https://github.com/deters/gestos/compare/v4.1.5...v4.1.6
[4.1.5]: https://github.com/deters/gestos/compare/v4.1.4...v4.1.5
[4.1.4]: https://github.com/deters/gestos/compare/v4.1.3...v4.1.4
[4.1.3]: https://github.com/deters/gestos/compare/v4.1.2...v4.1.3
[4.1.2]: https://github.com/deters/gestos/compare/v4.1.1...v4.1.2
[4.1.1]: https://github.com/deters/gestos/compare/v4.1.0...v4.1.1
[4.1.0]: https://github.com/deters/gestos/releases/tag/v4.1.0
