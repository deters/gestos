# Status: what each system has

Gestos is built for Linux and for macOS, often one at a time. This file says which features are
on each system, so that nothing done on one is forgotten on the other.

- **When you start:** read this file before you work on a feature.
- **When you merge into master:** change the lines that your work changes. Add a line for a new
  feature, and set the other system to "pending" if your work is only on one system.
- **This is a board, not a log:** keep one line per feature, as it is now. Git keeps the history.
  When a feature is done on both systems and released, remove its line.

Marks: **done**, **pending** (still to do there), **no** (not wanted there), **decide** (not
decided yet).

| Feature | macOS | Linux | Notes |
|---|---|---|---|
| "Welcome to Gestos" in five steps: choose the button, Accessibility, pick an action, draw it, try it | done | pending | Linux needs no Accessibility step. On macOS, in `macos/Sources/Welcome.swift`. |
| Welcome screen that says what Gestos does, before the first question | done | pending | |
| Main window hidden while the welcome is open, shown when it ends | done | pending | |
| Try the gesture in the welcome without running its action | done | pending | Uses `editing::recognized` and `gestos_recognized_gesture` (macOS). |
| Tour of the window: a spotlight on "Your Gestures", the actions and Settings, opening each page | done | pending | `macos/Sources/Tour.swift`. Ends on "Your Gestures". |
| Empty "Your Gestures": three still pencil-sketch arrows with short notes point to the gestures list, the action categories and Settings | done | pending | Design "Três setas" (page "Lista vazia de gestos do Gestos"), drawn in pencil and still. `macos/Sources/EmptyGestures.swift`. Linux shows "No Gestures" with one sentence. |
| Settings rows "Welcome to Gestos" and "Show Tour" | done | pending | Also in the Help menu on macOS. |
| "Draw Gesture" as a card: the action's name, a dotted area, the three steps under it | done | pending | Linux draws over the whole screen too, with the older layout. |
| "Draw Gesture" opens with an empty area, with no example, until a drawing is made | done | pending | `macos/Sources/GestureRecorder.swift`. |
| Drawing example in the welcome, in the welcome animation's style: the pointer draws a smooth glowing curve, no mouse | done | pending | `macos/Sources/GestureDemo.swift`; Linux has `ui/gesture_demo.rs`. |
| Wordless animation on the first welcome screen: smooth strokes inside and outside the window, then the action | done | pending | "Noturno brilhante" style chosen. `macos/Sources/WelcomeAnimation.swift`. With Reduce Motion on, it shows a play button. Without sentences saying what comes next. |
| "Devices" in Settings: which mice, touchpads and tablets draw | decide | done | macOS has "Touchpad Gestures" only. |

## Pending work

Work that is open, and where it stands. Remove a line when it's done.

| Work | Where | State |
|---|---|---|
| The menu bar doesn't show while the Gestos window is open | macOS | Set aside. The likely cause is in `AppWindow.show()` in `macos/Sources/GestosApp.swift`, where Gestos changes from a menu bar icon to a regular app. A fix was proposed (activate the Dock for a moment, then Gestos again) and isn't made. |
| Port to Linux the Mac work of Dec 31: welcome with its animation, tour, new "Draw Gesture" (empty area), empty "Your Gestures" with three pencil arrows | Linux | Next, planned for Jan 1. See the table above. |
| Redesign the Action Wheel screen: clicking the wheel's action row opens one window with everything, a name field when the wheel is a custom one, its items, and drawing its gesture | both | Not started. Draw the designs first, then build. |
| Usability review with new screenshots | both | Not started. The screenshots in `docs` are from 10.1.1. |
| Signing Mac builds made on a Mac with "Gestos Release Signing" | macOS | Decide. Mac builds are signed only by the GitHub workflow. The fix for importing the certificate with OpenSSL 3 is in master; it isn't checked whether a build on the Mac now signs with it. |
| Installing the latest beta in the "Alpine GNOME" virtual machine | Linux | Waiting for the owner's yes to restart the machine. |
