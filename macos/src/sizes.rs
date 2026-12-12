//! The sizes tiling gave windows, with the size each had before, for each app, as the GNOME
//! extension's `lib/sizes.js` keeps them. Apps save the size their windows have when they close,
//! as many do, Electron apps among them, so a window that opens again at a size tiling gave it
//! gets its own size back, in this session or a later one, for up to 30 days.

use crate::layout::{Rect, Size};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

/// How many windows of one app have their size remembered, the ones changed last kept.
pub const MAX_SIZES_PER_APP: usize = 10;
/// How long a size to undo is kept for an app that isn't opened again.
const CLOSED_SIZE_DAYS: u64 = 30;
/// How far from a size a window can be and still count as having it, as `tile.js` has it.
const SIZE_TOLERANCE: f64 = 32.0;
/// How long, in seconds, a window given the same size again keeps the time it was given it before.
/// Tiling gives every window its size each time it arranges them, many times a second while a
/// window is dragged, and the file would be written each time. The time only tells which sizes are
/// older than 30 days, and which size was given last.
const SAME_SIZE_SECONDS: u64 = 60;

/// A size given to a window of an app: its original size, the size given, and when, in seconds
/// since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(skip)]
    pub id: u64,
    pub original: Size,
    pub given: Size,
    pub time: u64,
}

fn has_size(frame: Size, size: Size) -> bool {
    (frame.width - size.width).abs() <= SIZE_TOLERANCE && (frame.height - size.height).abs() <= SIZE_TOLERANCE
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[derive(Debug, Default)]
pub struct Sizes {
    apps: BTreeMap<String, Vec<Entry>>,
    next_id: u64,
    path: Option<PathBuf>,
}

impl Sizes {
    /// The file they're kept in, beside the Mac's settings.
    pub fn path() -> PathBuf {
        crate::settings::path().with_file_name("given-sizes.json")
    }

    /// Reads the sizes as they're saved, leaving out ones older than 30 days.
    pub fn load() -> Self {
        let path = Self::path();
        let saved: BTreeMap<String, Vec<Entry>> =
            std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        let mut sizes = Sizes { path: Some(path), ..Sizes::default() };
        sizes.read(saved, now().saturating_sub(CLOSED_SIZE_DAYS * 24 * 60 * 60));
        sizes
    }

    fn read(&mut self, saved: BTreeMap<String, Vec<Entry>>, oldest: u64) {
        for (app, entries) in saved {
            let kept: Vec<Entry> = entries
                .into_iter()
                .filter(|entry| entry.time >= oldest)
                .map(|entry| {
                    self.next_id += 1;
                    Entry { id: self.next_id, ..entry }
                })
                .collect();
            if !kept.is_empty() {
                self.apps.insert(app, kept);
            }
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        if let Ok(text) = serde_json::to_string(&self.apps) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(path, text) {
                eprintln!("gestos: Couldn't save the sizes given to windows: {e}");
            }
        }
    }

    /// Remembers a size given to a window of an app, or updates the one it has. The app's oldest
    /// is forgotten past the most kept. Gives back the entry's ID.
    pub fn remember(&mut self, app: &str, id: Option<u64>, original: Size, given: Size) -> u64 {
        let time = now();
        let entries = self.apps.entry(app.to_string()).or_default();
        let id = match id.and_then(|id| entries.iter_mut().find(|e| e.id == id)) {
            // Nothing changed, so nothing is written.
            Some(entry)
                if entry.original == original
                    && entry.given == given
                    && time.saturating_sub(entry.time) < SAME_SIZE_SECONDS =>
            {
                return entry.id;
            }
            Some(entry) => {
                *entry = Entry { id: entry.id, original, given, time };
                entry.id
            }
            None => {
                self.next_id += 1;
                entries.push(Entry { id: self.next_id, original, given, time });
                self.next_id
            }
        };
        entries.sort_by(|a, b| b.time.cmp(&a.time).then(b.id.cmp(&a.id)));
        entries.truncate(MAX_SIZES_PER_APP);
        self.save();
        id
    }

    /// Forgets a size: the window is back at its own, or closed at it, so there's nothing to undo.
    pub fn forget(&mut self, app: &str, id: u64) {
        let Some(entries) = self.apps.get_mut(app) else { return };
        let before = entries.len();
        entries.retain(|entry| entry.id != id);
        let changed = entries.len() != before;
        if entries.is_empty() {
            self.apps.remove(app);
        }
        if changed {
            self.save();
        }
    }

    /// Takes the size remembered for a window of an app that's at a size tiling gave, the one
    /// given last if several were, other than those of windows still open. It's forgotten, as it's
    /// only used once.
    pub fn take(&mut self, app: &str, frame: Size, in_use: &HashSet<u64>) -> Option<Entry> {
        let found = self
            .apps
            .get(app)?
            .iter()
            .filter(|entry| !in_use.contains(&entry.id) && has_size(frame, entry.given))
            .max_by_key(|entry| (entry.time, entry.id))
            .copied()?;
        self.forget(app, found.id);
        Some(found)
    }
}

/// The original size of a window reopened at a size tiling gave it, where it is.
pub fn reopened_rect(frame: Rect, entry: &Entry) -> Rect {
    Rect::new(frame.x, frame.y, entry.original.width, entry.original.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: f64, height: f64) -> Size {
        Size { width, height }
    }

    #[test]
    fn a_window_reopened_at_a_size_given_gets_its_own_back_once() {
        let mut sizes = Sizes::default();
        sizes.remember("com.microsoft.VSCode", None, size(1200.0, 800.0), size(600.0, 800.0));
        let taken = sizes.take("com.microsoft.VSCode", size(610.0, 790.0), &HashSet::new()).unwrap();
        assert_eq!(taken.original, size(1200.0, 800.0));
        assert!(sizes.take("com.microsoft.VSCode", size(610.0, 790.0), &HashSet::new()).is_none());
    }

    #[test]
    fn a_window_at_another_size_is_left_as_its_app_opens_it() {
        let mut sizes = Sizes::default();
        sizes.remember("com.tinyspeck.slackmacgap", None, size(1200.0, 800.0), size(600.0, 800.0));
        assert!(sizes.take("com.tinyspeck.slackmacgap", size(900.0, 800.0), &HashSet::new()).is_none());
        assert!(sizes.take("other.app", size(600.0, 800.0), &HashSet::new()).is_none());
    }

    #[test]
    fn a_window_still_open_keeps_its_size() {
        let mut sizes = Sizes::default();
        let open = sizes.remember("app", None, size(1000.0, 700.0), size(500.0, 700.0));
        let in_use: HashSet<u64> = [open].into();
        assert!(sizes.take("app", size(500.0, 700.0), &in_use).is_none());
    }

    #[test]
    fn the_size_given_last_is_taken_first() {
        let mut sizes = Sizes::default();
        sizes.remember("app", None, size(1000.0, 700.0), size(500.0, 700.0));
        sizes.remember("app", None, size(1100.0, 750.0), size(505.0, 700.0));
        assert_eq!(sizes.take("app", size(500.0, 700.0), &HashSet::new()).unwrap().original, size(1100.0, 750.0));
    }

    #[test]
    fn keeps_the_last_ones_given_for_each_app() {
        let mut sizes = Sizes::default();
        for i in 0..15 {
            sizes.remember("app", None, size(1000.0 + i as f64, 700.0), size(500.0, 700.0));
        }
        assert_eq!(sizes.apps["app"].len(), MAX_SIZES_PER_APP);
    }

    #[test]
    fn the_same_size_given_again_is_not_written_again() {
        let dir = std::env::temp_dir().join(format!("gestos-sizes-{}", std::process::id()));
        let path = dir.join("given-sizes.json");
        let mut sizes = Sizes { path: Some(path.clone()), ..Sizes::default() };
        let id = sizes.remember("app", None, size(1000.0, 700.0), size(500.0, 700.0));
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        // Arranged again, at the same size.
        assert_eq!(sizes.remember("app", Some(id), size(1000.0, 700.0), size(500.0, 700.0)), id);
        assert!(!path.exists());
        // Given another size, it's written.
        assert_eq!(sizes.remember("app", Some(id), size(1000.0, 700.0), size(400.0, 700.0)), id);
        assert!(path.exists());
        assert_eq!(sizes.apps["app"].len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes_older_than_a_month_are_forgotten() {
        let mut sizes = Sizes::default();
        let old = Entry { id: 0, original: size(1.0, 1.0), given: size(1.0, 1.0), time: 10 };
        let new = Entry { time: 1000, ..old };
        sizes.read([("app".to_string(), vec![old, new])].into(), 500);
        assert_eq!(sizes.apps["app"].len(), 1);
    }
}
