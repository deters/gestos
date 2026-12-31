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
| Empty "Your Gestures": how to draw, and "Close Window", "Back", "Mission Control" to start | done | pending | Linux shows "No Gestures" with one sentence. |
| Settings rows "Welcome to Gestos" and "Show Tour" | done | pending | Also in the Help menu on macOS. |
| "Draw Gesture" as a card: the action's name, a dotted area, the three steps under it | done | pending | Linux draws over the whole screen too, with the older layout. |
| Drawing example: the pointer draws, a mouse beside it shows the button held | done | pending | `macos/Sources/GestureDemo.swift`; Linux has `ui/gesture_demo.rs`. |
| Wordless animation for the welcome | pending | pending | Four styles drawn; waiting for a choice before it goes in the app. |
| "Devices" in Settings: which mice, touchpads and tablets draw | decide | done | macOS has "Touchpad Gestures" only. |
