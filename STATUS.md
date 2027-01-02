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
| "Welcome to Gestos" in five steps: choose the button, Accessibility, pick an action, draw it, try it | done | done | Linux needs no Accessibility step. `macos/Sources/Welcome.swift`; Linux in `ui/welcome.rs`. |
| Welcome screen that says what Gestos does, before the first question | done | done | |
| Main window hidden while the welcome is open, shown when it ends | done | done | |
| Try the gesture in the welcome without running its action | done | done | macOS uses `editing::recognized`; Linux matches with `protractor::match_gesture` while it holds the editor lock. |
| Tour of the window: a spotlight on "Your Gestures", the actions and Settings, opening each page | done | done | `macos/Sources/Tour.swift`, `ui/tour.rs`. Ends on "Your Gestures". |
| Empty "Your Gestures": three still pencil-sketch arrows with short notes point to the gestures list, the action categories and Settings | done | done | Design "Três setas" (page "Lista vazia de gestos do Gestos"), drawn in pencil and still. `macos/Sources/EmptyGestures.swift`; Linux in `ui/empty_gestures.rs`, where a row scrolled out of sight is pointed to at the page's edge. |
| Settings rows "Welcome to Gestos" and "Show Tour" | done | done | Also in the Help menu on macOS; Linux's window has no such menu. |
| "Draw Gesture" as a card: the action's name, a dotted area, the three steps under it | done | done | Both darken the whole screen around the card. |
| "Draw Gesture" opens with an empty area, with no example, until a drawing is made | done | done | `macos/Sources/GestureRecorder.swift`, `ui/gesture_recorder.rs`. |
| "Draw Gesture" card light or dark, as the system's appearance is, instead of always dark | done | done | Asked by the owner on Jan 1, "que pode seguir o resto da interface". macOS: `drawColor` in `macos/Sources/GestureRecorder.swift`. Linux: the `draw-layer` CSS in `ui/main_window.rs`, with the class `dark` that `ui/gesture_recorder.rs` adds when libadwaita's style is dark. |
| Drawing example in the welcome, in the welcome animation's style: the pointer draws a smooth glowing curve, no mouse | done | done | `macos/Sources/GestureDemo.swift`, `ui/gesture_demo.rs`. |
| Wordless animation on the first welcome screen: smooth strokes inside and outside the window, then the action | done | done | "Noturno brilhante" style chosen. `macos/Sources/WelcomeAnimation.swift`, `ui/welcome_animation.rs`. With Reduce Motion on, macOS shows a play button; Linux always plays it. Without sentences saying what comes next. |
| "Devices" in Settings: which mice, touchpads and tablets draw | decide | done | macOS has "Touchpad Gestures" only. |
| An action wheel's details in one window: name (own wheels), gesture, the wheel large, and a popover on each direction to choose its action | done | done | Design 1, "Roda grande", of the page "Tela da Action Wheel do Gestos" (claude.ai/artifact/6zgpFkpXDjECouSmqWv9b2). macOS: `macos/Sources/ActionDetails.swift` and `WheelEditor` in `macos/Sources/ActionWheels.swift`. Linux: `show_wheel` in `ui/action_details.rs` and `wheel_view` in `ui/action_wheels.rs`. On Linux, deleting a wheel keeps the gestures that opened it, as before. |
| The details of a custom shortcut, a command and an advanced action in one window, as an action wheel's: name and gesture at the top, then the keys, the command or the steps in the middle, changed in place; Delete under them. A new one opens this window directly and is kept once it does something | done | done | Asked by the owner on Jan 2, "deixar esses diálogos coerentes entre si". macOS: `DetailsSheet` in `macos/Sources/ActionDetails.swift`, keys recorded in place by `KeysArea` in `macos/Sources/GestureRecorder.swift`. Linux: `ui/action_details.rs`, keys recorded in place by `keys_area` in `ui/shortcut_recorder.rs`, the command by `command_field` in `ui/command_editor.rs`. "New Advanced Action", "Set Shortcut", "Edit Command" and "Edit Steps" no longer open for them. The details of the actions that come with Gestos have the same box, with the gesture small. On Linux, not yet tried with Gestos running. |
| "Do a Gestos Action" in a step chooses its action in a popover, as a wheel's direction does | done | done | macOS: `StepActionChooser` in `macos/Sources/StepsEditor.swift`. Linux: `choose_step` in `ui/action_wheels.rs`. |
| "Add App" has Cancel at the bottom, as the other windows of macOS | done | no | Linux keeps Cancel at the start of the header, as its other windows have it. |
| Menu bar shows while a Gestos window is open, also when it hides by itself | done | no | Only macOS changes the app from a menu bar icon to a regular app. `takeMenuBar()` in `macos/Sources/GestosApp.swift`. Not yet tried on a Mac. |

## Pending work

Work that is open, and where it stands. Remove a line when it's done.

| Work | Where | State |
|---|---|---|
| Usability review with new screenshots | both | Not started. The screenshots in `docs` are from 10.1.1. |
| Signing Mac builds made on a Mac with "Gestos Release Signing" | macOS | Decide. Mac builds are signed only by the GitHub workflow. The fix for importing the certificate with OpenSSL 3 is in master; it isn't checked whether a build on the Mac now signs with it. |
| Installing the latest beta in the "Alpine GNOME" virtual machine | Linux | Waiting for the owner's yes to restart the machine. |
