# Screenshots

These are the images that the main README shows. For each image, this file says:

- what the image shows
- how Gestos is set up for it
- how to take it again

That way the next update can show the same scene with the current interface. The five scenes follow the images from before 10.0.0. Each one shows the same thing as before, in the 10.x interface.

When you take the images again, give them new file names, such as `-v11` in place of `-v10`, and change the names in the main README. GitHub and browsers can keep showing an old image when the file name stays the same.

## Common setup

- **System:** Ubuntu 24.04 with GNOME Shell 46 on Wayland. Default Adwaita theme in light mode, English, default font size. The images were taken in a headless shell with `gnome-shell --headless --wayland --virtual-monitor 1920x1080`. A normal GNOME session at 1920 × 1080 gives the same result.
- **Gestos:** 10.1.1, installed from the release .deb, with the Gestos GNOME extension turned on.
  - The extension asks for a newer GNOME, so on GNOME 46 version checks were turned off (`disable-extension-version-validation`).
  - On a current GNOME this step isn't needed.
- **Gestures:** loaded from [gestos_gnome.yaml](gestos_gnome.yaml). Copy it to `~/.config/gestos/gestos_gnome.yaml` and restart Gestos. It holds the nine gestures that the images show:
  - Toggle Tile Windows
  - Show Overview
  - Back
  - Forward
  - Close Window
  - Close
  - Home Folder
  - Next Track (Rhythmbox only)
  - Start recording (Super + R)
- **Apps installed:**
  - Rhythmbox, for the per-app gesture
  - GNOME Camera (Snapshot), for the advanced action
  - Console
  - Files
- **Settings:** as in preferences-v10.png below, including "Gesture Path" set to "Line".
- **Window images:** the window alone, with its shadow, as GNOME's screenshot tool takes it with "Window". The shadow adds a margin of about 60 pixels.
- **Desktop image:** the whole screen at 1920 × 1080.

## desktop-v10.png

The first image in the README, showing Gestos in use on a normal desktop.

### What it shows

- **Screen:** the whole desktop, with the top bar.
- **Left window:** Gestos at 880 × 1000 at the left edge. It shows "Your Gestures", with the nine gestures grouped by type and the drawing of each one.
- **Top right window:** Console, empty except for the prompt.
- **Bottom right window:** Files on the Home folder, in grid view.
- **Gesture path:** over Files, the path of a gesture being drawn, in the "Line" style. It is the "Close Window" L, going down and then right.
- **Pointer:** not shown.

### How to take it

1. Place the three windows with a 24-pixel gap:
   - Gestos at x 24, y 56, 880 × 1000
   - Console at x 928, y 56, 968 × 452
   - Files at x 928, y 532, 968 × 524

   GNOME 46 doesn't fully support "Automatic Tiling", so the windows were placed by hand. On a current GNOME, tiling gives a similar layout.
2. In Gestos, select "Your Gestures".
3. Hold the right button over Files and draw an L: down, then right.
4. Take the screenshot before you release the button, using a delay.

In the headless shell, the path was drawn without a real mouse:

1. Emit the `GestureStarted` signal on the session bus with `gdbus emit --session --object-path /io/github/deters/Gestos/Daemon --signal io.github.deters.Gestos.Daemon.GestureStarted`.
2. Move a Clutter virtual pointer along the L. The extension draws the path along the pointer, with its own code.
3. Take the screenshot.
4. Emit `GestureEnded`.

## search-actions-v10.png

Searching for an action that has no gesture yet.

### What it shows

- **Window:** the Gestos main window at 880 × 700, on "Your Gestures".
- **Search field:** "maximize".
- **Result:** the window says "No gestures match". Under "Create New Gesture" it lists these actions:
  - Maximize Window
  - Maximize window horizontally
  - Maximize window vertically
  - Toggle Maximized
  - Restore window
  - Run Command in Shell
  - Create Keyboard Shortcut: "Maximize"
  - Create Advanced Action: "Maximize"

### How to take it

1. Check that no gesture has "maximize" in its name.
2. On "Your Gestures", type "maximize" in "Search gestures and actions…".
3. Take the screenshot of the main window.

## gesture-per-app-v10.png

A gesture that works only in one app: "Next Track", only in Rhythmbox.

### What it shows

- **Window:** the Gestos main window at 880 × 700, on the page of "Rhythmbox Music Player" under "Actions inside Apps". The page title is "Actions inside Rhythmbox Music Player".
- **Page contents:**
  - "Custom Keyboard Shortcut…"
  - "Advanced Action…"
  - The gesture "Next Track", drawn as a straight line from left to right.

In 10.x, each app has its own page, so the page shows better than the dialog that the old image had. The dialog is in extra-gesture-per-app-dialog.png, as an option.

### How to take it

1. Install Rhythmbox.
2. In Gestos, open "Actions inside Apps" and choose "Rhythmbox Music Player".
3. Choose "Next Track" and draw a straight line from left to right. In gestos_gnome.yaml, this is the entry with `apps: [org.gnome.Rhythmbox3]`.
4. Take the screenshot of the main window on that page.

## custom-action-v10.png

An "Advanced Action" with several steps, drawn as a letter.

### What it shows

- **Window:** the editor of an "Advanced Action".
- **Name:** "Start recording".
- **Steps, in this order:**
  1. Open App: Camera
  2. Shortcut: R
  3. Shortcut: T
- **Trigger:** Super held, with the letter R drawn.
- **Button:** "Delete Gesture" at the bottom.

### How to take it

1. Install GNOME Camera (Snapshot).
2. Create an "Advanced Action" named "Start recording" with the three steps above. In gestos_gnome.yaml it is `do: "keyboard open org.gnome.Snapshot; press R; press T"`.
   - Write the app id without `.desktop`. With the suffix, the editor shows the file name instead of "Camera".
3. Hold Super and draw an R.
4. Open the gesture's editor and take the screenshot of it.

## preferences-v10.png

The settings on GNOME, as a user sets them up the first time. This image isn't in the README now: the Features section shows preferences-macos-v10.png.

### What it shows

- **Window:** the Gestos main window at 880 × 1000, on "Settings" at the end of the sidebar. The old image showed the separate "Preferences" window, which is now this page, so the new image is wider.
- **Gestures:**
  - "Mouse Gestures": "Right"
  - "Show Overview With Both Buttons": off
  - "Control Windows With the Middle Button": off
  - "Allow Middle Click Paste": on
  - "Gesture Path": "Line"
  - "Target App": "Active App"
  - "Disable Gestures In": empty
- **Window Tiling:**
  - "Automatic Tiling": "Tile Automatically"
  - "Window Gap": 40
  - "Never Minimize": empty
- **GNOME Extension:** "Gestos", "Running", on.
- **Bottom of the image:** the top of the "Your Gestures" section ("Export Gestures", "Import Gestures").

### How to take it

1. Set the options above.
2. Select "Settings" in the sidebar and scroll to the top.
3. Take the screenshot of the main window.

## preferences-macos-v10.png

The settings on macOS. The README shows this image in the Features section.

### What it shows

- **Window:** the Settings page of Gestos 10.1.1 on macOS, the window alone, 1032 × 1688 pixels.
- **Gestures:**
  - "Mouse Gestures": "Right"
  - "Touchpad Gestures": "Three Fingers"
  - "Four Fingers": "Resize Windows"
  - "Mission Control With Both Buttons": on
  - "Show Gesture Path": on
  - "Target App": "App Under Pointer"
  - "Disable Gestures In": one app, `com.microsoft.rdc.macos`
- **Window Tiling:**
  - "Automatic Tiling": "Tile Automatically"
  - "Window Gap": 28
  - "Tiling Shortcut": Control-Option-T
  - "Never Minimize": Gestos

### How to take it

1. On a Mac with Gestos 10.1.1, set the options above in Settings.
2. Open Settings and scroll to the top.
3. Take the screenshot of the window alone, with Command-Shift-4 and then Space.

## Option: extra-gesture-per-app-dialog.png

This image isn't in the README. It is the "Draw Gesture" dialog of "Next Track", with the Rhythmbox icon in its corner and the line from left to right. It is the same dialog as in the old gesture-per-app.png. To take it, open "Next Track" on the Rhythmbox page and take the screenshot of the dialog.
