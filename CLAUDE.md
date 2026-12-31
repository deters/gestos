# Gestos

## No shortcuts through other programs

- Use a library Gestos already depends on before running a command-line program for the same
  thing: GSettings through `gio`, not `gsettings`; `/proc`, not `pgrep` or `pkill`; D-Bus through
  `zbus`, not `gdbus` or `busctl`.
- Never leave a helper program running beside the daemon or the input service. Anything needed
  for as long as Gestos runs happens in a thread of its own, with a GLib main loop if what it
  watches needs one.
- Don't copy a shortcut because the code around it takes one. Fix that code too, or say why not.
- When running a program really is the best choice, such as a user's own command or a tool that
  has no library, say so while discussing the change's edge cases, so the user decides.

## Installing only what's on GitHub

- Nothing is installed on a computer, a Mac above all, that isn't on GitHub. Work done on a Mac
  is committed and pushed to a branch before any build of it is installed, and never left on the
  Mac alone.
- Before installing a build made from a clone, run `build-aux/check-pushed.sh`. It stops when
  there are changes that aren't committed, commits that aren't pushed, or a branch that isn't on
  GitHub. `macos/build.sh` runs it first. A build from GitHub, a release's or a workflow run's,
  needs no check.

## What each system has

- [STATUS.md](STATUS.md) says which features are on macOS and which are on Linux. Read it before
  you work on a feature, and change it in the commit that merges your work into master: set the
  other system to "pending" when your work is on one system only. Keep it to one line per feature.

## Changelog

[CHANGELOG.md](CHANGELOG.md) follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Each release's page on GitHub is its section there.

- Every change a user would notice adds an entry under `## [Unreleased]`, in the same commit as
  the change. A fix to something not released yet changes that entry instead of adding one.
- Entries go under `### Added`, `### Changed`, `### Deprecated`, `### Removed`, `### Fixed` or
  `### Security`, in that order.
- Keep entries short: one sentence each, two at most, with what a user notices. "New option
  "Never Minimize" in Settings: tiling does not minimize the windows of the apps in this list.",
  '"Four Fingers" now acts on the window under the pointer.', and under Fixed, what was wrong:
  "Closing some windows could crash GNOME." Leave out the details the app shows, and changes
  few users would notice. No bold headings, no selling: it's a record of changes, not an
  announcement. Nothing on how it's built: no extensions, D-Bus or threads.
- Use what a user would want to do only as a test: would they understand the entry, and see
  why it's useful? If not, add the one thing that's missing. Still write the entry as what
  changed, not as "You can now …".
- An entry about an action or an option names it in quotes, as the app shows it: 'New action
  "Toggle Middle Click Paste": turns middle click paste on or off.'. When a change hides
  something, say in a few words how to get it back.
- When something doesn't work everywhere, the entry ends by saying where it does, in
  parentheses: "(GNOME)", "(GNOME, KDE, X11)". A change to how it works on one desktop starts
  with it: "On GNOME, …".
- Write in simple English, for readers whose first language isn't English, as Google's
  "Write for a global audience" and Microsoft's "Global communications" guides say: short
  sentences with one idea each, common words, the same word for the same thing every time, and
  the whole sentence, with its "the", "that" and "is". No idioms or phrasal verbs, like "takes
  over" or "leaves out": "replaces", "doesn't show". "Such as" for examples, not "like", and
  "because" for reasons, not "as" or "since".
- Before committing any text for users, reread it for what makes text read as AI-written:
  claims and slogans, vague comparatives like "smoother" or "better" with nothing behind them,
  marketing phrases like "in one click" or "no more", and fragments used for punch.
- Also reread each line for confusion: a long name quoted inside another one's description,
  reasons tacked on at the end, several clauses in one sentence, "it" or "they" without a clear
  subject. Say the thing directly.
- To release, run `packaging/bump-version.sh <major|minor|patch>`. It moves what's under
  Unreleased to the new version, dated, and refuses to release with nothing there. Pushing the
  tag publishes that section.
- A beta's page shows what's under Unreleased.
