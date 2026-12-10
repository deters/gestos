//! Tiling on macOS: which Spaces and windows are tiled, the size each window had before, and
//! putting them where `tile.js` says. It follows the GNOME extension's tiling, Space by Space as
//! GNOME tiles workspace by workspace, with what macOS can't do left out.

use crate::layout::{Layout, Rect, Size};
use crate::sizes::{self, Sizes};
use crate::windows::{self, Element, SpaceId, Win, WindowId};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Which Spaces are tiled, and which tiling automatically leaves alone, kept for when Gestos starts
/// again, as after an update, for as long as the login session lasts: its Spaces are numbered
/// again in the next one.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Remembered {
    session: String,
    tiled: Vec<SpaceId>,
    kept_untiled: Vec<SpaceId>,
}

impl Remembered {
    fn path() -> std::path::PathBuf {
        crate::settings::path().with_file_name("tiled-spaces.json")
    }

    /// What was kept in this login session, if anything.
    fn load() -> Option<Self> {
        let session = windows::session_id()?;
        let text = std::fs::read_to_string(Self::path()).ok()?;
        let remembered: Remembered = serde_json::from_str(&text).ok()?;
        (remembered.session == session).then_some(remembered)
    }
}

/// How long after Gestos moves or resizes a window the changes it's told about are taken as its
/// own, and not the user's.
const OWN_CHANGE_TIME: Duration = Duration::from_millis(600);
/// How long after Gestos minimizes a window for room, or shows it again, macOS's word that it was
/// minimized or shown is taken as Gestos's own doing, and not the user's: macOS tells late, after
/// its animation, and may tell of one while Gestos already did the other.
const OWN_MINIMIZE_TIME: Duration = Duration::from_secs(2);
/// How many times a window that keeps leaving its tile is put back, within the time below, as the
/// extension has it.
const MAX_TILE_RETURNS: usize = 3;
const TILE_RETURN_PERIOD: Duration = Duration::from_secs(5);
/// How much smaller than its tile a window may be and still fill it: terminals only take whole
/// lines and columns, and leave the rest of the tile empty.
const TILE_SLACK: f64 = 40.0;
/// How long a window that was closed through Gestos has to stay open to be tiled again, as some
/// apps take long to close, and would save the size of the tile if it came back before.
const CLOSE_REJOIN: Duration = Duration::from_secs(5);
/// How far off a window can be and still count as where it was put, as apps round their size.
const PLACE_TOLERANCE: f64 = 2.0;

struct Tiled {
    element: Win,
    /// The Space it was tiled on.
    space: SpaceId,
    /// Its size and place before it was tiled, or where the user last left it.
    original: Rect,
    tile: Option<Rect>,
    /// The smallest size it's been seen to take.
    minimum: Option<Size>,
    asked_at: Option<Instant>,
    /// When it was put back in its tile, lately, after leaving it.
    returns: Vec<Instant>,
    /// Its app, by bundle ID, which may save the size tiling gave it.
    app: Option<String>,
    /// The size tiling gave it, as remembered for its app.
    entry: Option<u64>,
    /// Whether its app doesn't let it be resized: it's tiled at its own size, and the others make
    /// room for it.
    fixed: bool,
}

/// A window set apart from tiling for now. It keeps its original size and place, for when it's
/// back.
struct Apart {
    element: Win,
    space: SpaceId,
    original: Rect,
    why: Aside,
    /// How small it can get, as found while it was tiled, so that it only comes back where it
    /// fits.
    minimum: Option<Size>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aside {
    /// Gestos minimized it, as there's no room for it.
    ForRoom,
    /// The user minimized it.
    Minimized,
    FullScreen,
    /// It fills its screen, as a window zoomed or opened maximized does, as GNOME sets maximized
    /// windows aside.
    Maximized,
    /// Snapped to a side or a corner of its screen, as macOS 15 does: it keeps its place, and the
    /// others are tiled in the room left, as GNOME does with snapped windows.
    Snapped,
}

pub struct Tiler {
    layout: Layout,
    /// The Spaces tiled.
    tiled: HashSet<SpaceId>,
    /// While tiling is automatic, the Spaces Toggle Tile Windows stopped, which stay so until
    /// Gestos starts again, as GNOME keeps a workspace untiled until the next session.
    kept_untiled: HashSet<SpaceId>,
    /// Whether every Space is tiled, as it's shown, unless it's kept untiled.
    automatic: bool,
    gap: f64,
    /// The apps whose windows are never minimized for lack of room, by bundle ID.
    pub never_minimized: Vec<String>,
    /// The sizes given to windows, for apps that save them.
    sizes: Sizes,
    /// What was tiled before Gestos started again, until it's tiled again.
    restoring: Option<Remembered>,
    /// When Gestos last minimized each window for room, or showed it again.
    minimized_here: HashMap<WindowId, Instant>,
    /// Windows being closed through Gestos, which don't join again for a while.
    closing: HashMap<WindowId, Instant>,
    /// The tiled windows, the one touched last first.
    order: Vec<WindowId>,
    windows: HashMap<WindowId, Tiled>,
    /// Windows apart, the one set apart last first.
    apart: Vec<(WindowId, Apart)>,
    /// Where each snapped window was last seen, to tell the user moving it away from resizing it.
    snapped_at: HashMap<WindowId, Rect>,
    /// Whether a snapped window was resized while the button was down, so the others are tiled
    /// again in the room it leaves once it's let go.
    snapped_resized: bool,
    dragged: Option<WindowId>,
    pub mouse_down: bool,
    /// Whether four fingers resize the window, rather than move it, while the button counts as
    /// down: it keeps the size they give it from the start.
    pub resizing: bool,
    pointer_x: f64,
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= PLACE_TOLERANCE
}

/// The area a rectangle is on: the one with its middle, or else the first, the main screen's.
pub fn area_of(rect: Rect, areas: &[Rect]) -> Option<Rect> {
    let (x, y) = rect.center();
    areas.iter().find(|area| area.contains(x, y)).or(areas.first()).copied()
}

impl Tiler {
    pub fn new() -> Result<Self, String> {
        Ok(Tiler {
            layout: Layout::new()?,
            tiled: HashSet::new(),
            kept_untiled: HashSet::new(),
            automatic: false,
            gap: 0.0,
            never_minimized: Vec::new(),
            sizes: Sizes::load(),
            restoring: Remembered::load(),
            minimized_here: HashMap::new(),
            closing: HashMap::new(),
            order: Vec::new(),
            windows: HashMap::new(),
            apart: Vec::new(),
            snapped_at: HashMap::new(),
            snapped_resized: false,
            dragged: None,
            mouse_down: false,
            resizing: false,
            pointer_x: 0.0,
        })
    }

    pub fn gap(&self) -> f64 {
        self.gap
    }

    pub fn set_gap(&mut self, gap: f64) {
        self.gap = gap;
    }

    /// The tiled windows, and the apps they're of, so that each one's closing is watched.
    pub fn tiled_windows(&self) -> impl Iterator<Item = (WindowId, &Win)> {
        self.windows.iter().map(|(id, window)| (*id, &window.element))
    }

    fn is_tracked(&self, id: WindowId) -> bool {
        self.windows.contains_key(&id) || self.apart.iter().any(|(apart, _)| *apart == id)
    }

    /// Whether any Space is tiled, which windows changing then matters to.
    /// The processes of the windows tiled or set aside, which must be watched for them to close.
    pub fn watched_pids(&self) -> impl Iterator<Item = i32> + '_ {
        self.windows.values().map(|w| &w.element).chain(self.apart.iter().map(|(_, a)| &a.element)).map(|w| w.pid())
    }

    pub fn any(&self) -> bool {
        !self.tiled.is_empty()
    }

    /// Whether the Space in front is tiled.
    pub fn is_tiled_here(&self) -> bool {
        self.tiled.contains(&windows::active_space())
    }

    /// Toggle Tile Windows: tiles the Space in front, or puts its windows back. While tiling is
    /// automatic, one stopped this way stays so until Gestos starts again.
    pub fn toggle_here(&mut self, gap: f64, areas: &[Rect]) {
        let space = windows::active_space();
        if self.tiled.contains(&space) {
            self.untile(space, areas);
            if self.automatic {
                self.kept_untiled.insert(space);
            }
        } else {
            self.kept_untiled.remove(&space);
            self.tile(space, gap, areas);
        }
        self.remember();
    }

    /// Keeps which Spaces are tiled, for when Gestos starts again in this login session. Not as
    /// Gestos quits, which puts every window back but keeps the Spaces tiled.
    fn remember(&self) {
        let Some(session) = windows::session_id() else { return };
        let remembered = Remembered {
            session,
            tiled: self.tiled.iter().copied().collect(),
            kept_untiled: self.kept_untiled.iter().copied().collect(),
        };
        let path = Remembered::path();
        if let Ok(text) = serde_json::to_string(&remembered) {
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("gestos: Couldn't keep which Spaces are tiled in {}: {e}", path.display());
            }
        }
    }

    /// Tiles the Spaces that were tiled before Gestos started again, and leaves alone the ones
    /// tiling automatically left alone. Only once, after tiling first starts. Returns whether the
    /// Space in front changed.
    pub fn restore(&mut self, gap: f64, areas: &[Rect]) -> bool {
        let Some(remembered) = self.restoring.take() else { return false };
        self.kept_untiled = remembered.kept_untiled.into_iter().collect();
        let space = windows::active_space();
        for tiled in remembered.tiled {
            if !self.kept_untiled.contains(&tiled) && !self.tiled.contains(&tiled) {
                if tiled == space {
                    self.tile(space, gap, areas);
                } else {
                    // Its windows join once it's shown.
                    self.tiled.insert(tiled);
                }
            }
        }
        if self.kept_untiled.contains(&space) && self.tiled.contains(&space) {
            self.untile(space, areas);
        }
        self.remember();
        true
    }

    /// Tiles a Space's windows, the frontmost one keeping its size. A Space with no windows is
    /// tiled too, for those that open there next.
    fn tile(&mut self, space: SpaceId, gap: f64, areas: &[Rect]) {
        self.tiled.insert(space);
        self.gap = gap;
        let joined = self.adopt_on_screen(areas);
        println!("gestos: Tiling Space {space}, {joined} windows.");
        self.arrange(areas);
    }

    /// Tiles every Space, as each is shown, or puts them all back. Turned on, it tiles the Space in
    /// front at once: the others can only be seen once they're in front.
    pub fn set_automatic(&mut self, automatic: bool, gap: f64, areas: &[Rect]) {
        // Only a change counts, as GNOME's does: saving another setting keeps the Spaces stopped.
        if self.automatic == automatic {
            return;
        }
        self.kept_untiled.clear();
        self.automatic = automatic;
        println!("gestos: Tiling {}.", if automatic { "every Space" } else { "only the Spaces chosen" });
        if automatic {
            let space = windows::active_space();
            if !self.tiled.contains(&space) {
                self.tile(space, gap, areas);
            }
        } else {
            self.stop(areas);
        }
        self.remember();
    }

    /// Another Space is in front: one tiled gets the windows that came meanwhile, and one not yet
    /// tiled is, while tiling is automatic. Returns whether anything is tiled there.
    pub fn space_shown(&mut self, gap: f64, areas: &[Rect]) -> bool {
        let space = windows::active_space();
        if self.tiled.contains(&space) {
            self.adopt_on_screen(areas);
            self.arrange(areas);
            true
        } else if self.automatic && !self.kept_untiled.contains(&space) {
            self.tile(space, gap, areas);
            true
        } else {
            false
        }
    }

    /// Tiles the windows on screen that aren't yet, when the Space in front is tiled. They join
    /// front to back, so the frontmost is the one touched last.
    fn adopt_on_screen(&mut self, areas: &[Rect]) -> usize {
        if !self.is_tiled_here() {
            return 0;
        }
        self.closing.retain(|_, at| at.elapsed() < CLOSE_REJOIN);
        let on_screen = windows::on_screen();
        let mut apps: HashMap<i32, Vec<Element>> = HashMap::new();
        let mut joined = 0;
        let own = std::process::id() as i32;
        for window in on_screen.iter().rev() {
            if self.is_tracked(window.id) || self.closing.contains_key(&window.id) {
                continue;
            }
            // Gestos's own windows through AppKit, and other apps' through Accessibility.
            let element = if window.pid == own {
                let Some(own_window) = windows::own_window(window.id) else { continue };
                own_window
            } else {
                let elements = apps.entry(window.pid).or_insert_with(|| Element::app(window.pid).windows());
                let Some(element) = elements.iter().find(|e| e.window_id() == Some(window.id)) else { continue };
                Win::Ax(element.clone())
            };
            if element.is_tileable() {
                if let Some(frame) = element.frame() {
                    // One its app opened again at a size tiling gave it joins at its own size.
                    if let Some(original) = self.take_closed_size(&element, frame) {
                        self.join(window.id, element, original);
                    } else if fills_area(frame, areas) {
                        // One that opens maximized stays so, set aside until it's back to normal.
                        println!("gestos: Window {} fills its screen, and is set aside until it doesn't.", window.id);
                        let space = windows::active_space();
                        self.apart.insert(0, (window.id, Apart { element, space, original: frame, why: Aside::Maximized, minimum: None }));
                        continue;
                    } else if is_snapped(frame, areas) {
                        // One snapped stays so, keeping its side, as the user put it there.
                        println!("gestos: Window {} is snapped, and keeps its place until it's moved.", window.id);
                        let space = windows::active_space();
                        self.snapped_at.insert(window.id, frame);
                        self.apart.insert(0, (window.id, Apart { element, space, original: frame, why: Aside::Snapped, minimum: None }));
                        continue;
                    } else {
                        self.join(window.id, element, frame);
                    }
                    joined += 1;
                }
            }
        }
        joined
    }

    fn join(&mut self, id: WindowId, element: Win, original: Rect) {
        println!("gestos: Window {id} ({}) joins at {original:?}.", element.title());
        self.order.retain(|other| *other != id);
        self.order.insert(0, id);
        let space = windows::active_space();
        let app = windows::bundle_id(element.pid());
        let fixed = element.is_fixed_size();
        self.windows.insert(id, Tiled { element, space, original, tile: None, minimum: None, asked_at: None, returns: Vec::new(), app, entry: None, fixed });
    }

    /// How a window was before tiling, if its app opened it again at a size tiling gave one of its
    /// windows, which it saved as it closed. Not one of a window of the app still open.
    fn take_closed_size(&mut self, element: &Win, frame: Rect) -> Option<Rect> {
        let app = windows::bundle_id(element.pid())?;
        let in_use: HashSet<u64> = self.windows.values().filter_map(|w| w.entry).collect();
        let entry = self.sizes.take(&app, frame.size(), &in_use)?;
        let original = sizes::reopened_rect(frame, &entry);
        println!("gestos: {app} opened a window at a size tiling gave it; it gets {original:?} back.");
        Some(original)
    }

    /// Windows open as Gestos starts, or that open while their Space isn't tiled: one its app
    /// opened at a size tiling gave it gets its own size back.
    pub fn fix_reopened(&mut self, areas: &[Rect]) {
        let own = std::process::id() as i32;
        let mut apps: HashMap<i32, Vec<Element>> = HashMap::new();
        for window in windows::on_screen() {
            if self.is_tracked(window.id) || window.pid == own {
                continue;
            }
            let elements = apps.entry(window.pid).or_insert_with(|| Element::app(window.pid).windows());
            let Some(element) = elements.iter().find(|e| e.window_id() == Some(window.id)).cloned() else { continue };
            let element = Win::Ax(element);
            let Some(frame) = element.frame() else { continue };
            if let Some(original) = self.take_closed_size(&element, frame) {
                element.set_frame(self.restored(original, areas));
            }
        }
    }

    /// Forgets the size given to a window, which is back at its own, or closed at it.
    fn forget_given(&mut self, id: WindowId) {
        if let Some(window) = self.windows.get_mut(&id) {
            if let (Some(app), Some(entry)) = (&window.app, window.entry.take()) {
                self.sizes.forget(app, entry);
            }
        }
    }

    fn leave(&mut self, id: WindowId) -> Option<Tiled> {
        self.order.retain(|other| *other != id);
        self.windows.remove(&id)
    }

    /// A window's original size and place, kept on its screen and no bigger than it, as screens
    /// may have changed meanwhile.
    fn restored(&self, original: Rect, areas: &[Rect]) -> Rect {
        area_of(original, areas)
            .map(|area| {
                let size = self.layout.fit_size(original.size(), area.size());
                self.layout.keep_inside(Rect::new(original.x, original.y, size.width, size.height), area)
            })
            .unwrap_or(original)
    }

    /// Stops tiling a Space, and gives its windows their original sizes and places back.
    fn untile(&mut self, space: SpaceId, areas: &[Rect]) {
        self.tiled.remove(&space);
        let ids: Vec<WindowId> = self.windows.iter().filter(|(_, w)| w.space == space).map(|(id, _)| *id).collect();
        for id in ids {
            self.forget_given(id);
            if let Some(window) = self.leave(id) {
                window.element.set_frame(self.restored(window.original, areas));
            }
        }
        // Those minimized for lack of room stay minimized, at their own sizes, as on Linux: shown
        // all at once, they would pile up over the others. Each comes back when the user opens it.
        self.apart.retain(|(_, apart)| apart.space != space);
        if self.dragged.is_some_and(|id| !self.windows.contains_key(&id)) {
            self.dragged = None;
        }
        println!("gestos: Space {space} isn't tiled anymore; its windows have their sizes back.");
    }

    /// Stops tiling every Space, as when Gestos quits.
    pub fn stop(&mut self, areas: &[Rect]) {
        for space in self.tiled.clone() {
            self.untile(space, areas);
        }
    }

    /// The screens changed: a display was plugged in or out, or the Dock or the menu bar take
    /// other room. A window macOS moved off a display that's gone is tiled where macOS put it, at
    /// its own size as far as the screen holds it, as GNOME does once the Shell has moved them.
    pub fn screens_changed(&mut self, areas: &[Rect]) {
        let on_a_screen = |rect: Rect| {
            let (x, y) = rect.center();
            areas.iter().any(|area| area.contains(x, y))
        };
        for (id, window) in self.windows.iter_mut() {
            if on_a_screen(window.original) {
                continue;
            }
            let Some(frame) = window.element.frame() else { continue };
            let Some(area) = area_of(frame, areas) else { continue };
            println!("gestos: Window {id} is on another screen now, as its screen is gone.");
            window.original =
                Rect::new(frame.x, frame.y, window.original.width.min(area.width), window.original.height.min(area.height));
        }
        // One minimized for room comes back on the main screen.
        for (_, apart) in self.apart.iter_mut() {
            if on_a_screen(apart.original) {
                continue;
            }
            let Some(area) = areas.first() else { continue };
            apart.original =
                Rect::new(area.x, area.y, apart.original.width.min(area.width), apart.original.height.min(area.height));
        }
        self.arrange(areas);
    }

    /// Puts each tiled window where `tile.js` says, screen by screen. While one is dragged, it's
    /// left where it is and the others make room for it.
    pub fn arrange(&mut self, areas: &[Rect]) {
        if !self.is_tiled_here() {
            return;
        }
        let space = windows::active_space();
        let visible: HashSet<WindowId> = windows::on_screen().iter().map(|w| w.id).collect();
        let dragged = self.dragged;
        // Windows on another Space keep their tiles until they're seen again.
        let mut entries: Vec<(WindowId, Rect, bool)> = self
            .order
            .iter()
            .filter(|id| visible.contains(id) && self.windows[id].space == space)
            .filter_map(|id| {
                let window = &self.windows[id];
                let rect = if Some(*id) == dragged { window.element.frame()? } else { window.original };
                Some((*id, rect, false))
            })
            .collect();
        // Windows minimized for room come back when there's room, unless a drag is under way.
        if dragged.is_none() {
            entries.extend(
                self.apart.iter().filter(|(_, a)| a.why == Aside::ForRoom && a.space == space).map(|(id, a)| (*id, a.original, true)),
            );
        }

        // Where the Space's snapped windows are: they keep their side, as on GNOME.
        let snapped: Vec<Rect> = self
            .apart
            .iter()
            .filter(|(_, a)| a.why == Aside::Snapped && a.space == space && !a.element.is_minimized())
            .filter_map(|(_, a)| a.element.frame())
            .collect();
        for area in areas {
            let group: Vec<&(WindowId, Rect, bool)> =
                entries.iter().filter(|(_, rect, _)| area_of(*rect, areas) == Some(*area)).collect();
            if group.is_empty() {
                continue;
            }
            // The others are tiled in the room the snapped ones leave.
            let taken: Vec<Rect> = snapped.iter().filter(|rect| area_of(**rect, areas) == Some(*area)).copied().collect();
            let room = if taken.is_empty() { *area } else { self.layout.free_area(*area, &taken) };
            let rects: Vec<Rect> = group.iter().map(|(_, rect, _)| *rect).collect();
            let minimums: Vec<(usize, Size)> = group
                .iter()
                .enumerate()
                .filter_map(|(i, (id, rect, parked))| {
                    // One of a fixed size keeps its size, as on GNOME.
                    let fixed = if *parked {
                        self.apart.iter().find(|(apart, _)| apart == id)?.1.element.is_fixed_size()
                    } else {
                        self.windows.get(id)?.fixed
                    };
                    if fixed {
                        return Some((i, rect.size()));
                    }
                    let minimum = if *parked {
                        self.apart.iter().find(|(apart, _)| apart == id)?.1.minimum?
                    } else {
                        self.windows.get(id)?.minimum?
                    };
                    self.layout.is_believable_minimum(minimum, area.size()).then_some((i, minimum))
                })
                .collect();
            // Windows of the apps never to minimize, by their index.
            let kept: Vec<usize> = group
                .iter()
                .enumerate()
                .filter(|(_, (id, _, parked))| {
                    let app = if *parked {
                        self.apart.iter().find(|(apart, _)| apart == id).and_then(|(_, a)| windows::bundle_id(a.element.pid()))
                    } else {
                        self.windows.get(id).and_then(|w| w.app.clone())
                    };
                    app.is_some_and(|app| self.never_minimized.contains(&app))
                })
                .map(|(i, _)| i)
                .collect();
            let placed = self.layout.tile_windows(&rects, room, self.gap, &minimums, &kept);
            for ((id, _, parked), rect) in group.iter().zip(placed) {
                self.place(*id, *parked, rect, dragged);
            }
        }
    }

    fn place(&mut self, id: WindowId, parked: bool, rect: Option<Rect>, dragged: Option<WindowId>) {
        if parked {
            if let Some(rect) = rect {
                let Some(index) = self.apart.iter().position(|(apart, _)| *apart == id) else { return };
                let (_, apart) = self.apart.remove(index);
                println!("gestos: Window {id} comes back, as there's room.");
                apart.element.set_minimized(false);
                self.minimized_here.insert(id, Instant::now());
                let fixed = apart.element.is_fixed_size();
                self.order.push(id);
                self.windows.insert(
                    id,
                    Tiled {
                        app: windows::bundle_id(apart.element.pid()),
                        element: apart.element,
                        space: apart.space,
                        original: apart.original,
                        tile: None,
                        minimum: apart.minimum,
                        asked_at: None,
                        returns: Vec::new(),
                        entry: None,
                        fixed,
                    },
                );
                self.put(id, rect);
            }
            return;
        }
        if Some(id) == dragged {
            return;
        }
        match rect {
            Some(rect) => self.put(id, rect),
            // There's no room for it even at the smallest size: it's minimized until there is.
            None if dragged.is_none() => {
                self.forget_given(id);
                let Some(window) = self.leave(id) else { return };
                println!("gestos: Window {id} is minimized, as there's no room for it.");
                window.element.set_frame(window.original);
                window.element.set_minimized(true);
                self.minimized_here.insert(id, Instant::now());
                self.apart.insert(0, (id, Apart { element: window.element, space: window.space, original: window.original, why: Aside::ForRoom, minimum: window.minimum }));
            }
            None => {}
        }
    }

    fn put(&mut self, id: WindowId, rect: Rect) {
        let Some(window) = self.windows.get_mut(&id) else { return };
        window.tile = Some(rect);
        let frame = window.element.frame();
        let there = frame.is_some_and(|f| close(f.x, rect.x) && close(f.y, rect.y) && close(f.width, rect.width) && close(f.height, rect.height));
        if !there {
            window.asked_at = Some(Instant::now());
            window.element.set_frame(rect);
        }
        // Kept with its original size, as its app may save the one given.
        if let Some(app) = window.app.clone() {
            window.entry = Some(self.sizes.remember(&app, window.entry, window.original.size(), rect.size()));
        }
    }

    fn id_of(&self, element: &Win) -> Option<WindowId> {
        element.window_id().or_else(|| {
            self.windows
                .iter()
                .find(|(_, w)| w.element == *element)
                .map(|(id, _)| *id)
                .or_else(|| self.apart.iter().find(|(_, a)| a.element == *element).map(|(id, _)| *id))
        })
    }

    /// Whether Gestos minimized a window for room, or showed it again, a moment ago.
    fn is_own_minimizing(&self, id: WindowId) -> bool {
        self.minimized_here.get(&id).is_some_and(|at| at.elapsed() < OWN_MINIMIZE_TIME)
    }

    fn is_own_change(&self, id: WindowId) -> bool {
        self.windows.get(&id).and_then(|w| w.asked_at).is_some_and(|at| at.elapsed() < OWN_CHANGE_TIME)
    }

    /// An app opened windows: those on screen and tileable join, as the one touched last.
    /// Returns whether any did.
    pub fn app_opened_windows(&mut self, areas: &[Rect]) -> bool {
        if !self.is_tiled_here() {
            self.fix_reopened(areas);
            return false;
        }
        self.adopt_on_screen(areas) > 0
    }

    /// A window closed. Returns whether the tiles change.
    pub fn window_closed(&mut self, element: &Win) -> bool {
        let Some(id) = self.id_of(element) else { return false };
        let apart = self.apart.len();
        self.apart.retain(|(other, _)| *other != id);
        self.snapped_at.remove(&id);
        let left = self.leave(id).is_some();
        if left {
            println!("gestos: Window {id} closed.");
        }
        left || apart != self.apart.len()
    }

    /// A window was minimized. One the user minimized leaves the tiles until it's shown again.
    pub fn window_minimized(&mut self, element: &Win) -> bool {
        let Some(id) = self.id_of(element) else { return false };
        // macOS tells late: one Gestos minimized for room and has shown again since isn't
        // minimized anymore, and that isn't the user minimizing it.
        if self.is_own_minimizing(id) || !element.is_minimized() {
            return false;
        }
        let Some(window) = self.leave(id) else { return false };
        println!("gestos: Window {id} was minimized, and leaves the tiles until it's back.");
        self.apart.insert(0, (id, Apart { element: window.element, space: window.space, original: window.original, why: Aside::Minimized, minimum: window.minimum }));
        true
    }

    /// A window was shown again. Whether the user or Gestos minimized it, it comes back as the
    /// one touched last, and the others make room for it.
    pub fn window_shown(&mut self, element: &Win) -> bool {
        let Some(id) = self.id_of(element) else { return false };
        if self.windows.contains_key(&id) {
            return false;
        }
        // Told late about one Gestos showed for a moment, and minimized for room again since.
        if self.is_own_minimizing(id) || element.is_minimized() {
            return false;
        }
        let Some(index) = self.apart.iter().position(|(apart, _)| *apart == id) else { return false };
        let (_, apart) = self.apart.remove(index);
        println!("gestos: Window {id} is back.");
        self.join(id, apart.element, apart.original);
        // How small it can get is still known, so the others make the room it needs at once.
        if let Some(window) = self.windows.get_mut(&id) {
            window.minimum = apart.minimum;
        }
        true
    }

    /// A window was moved or resized. Returns what to do about it.
    pub fn window_changed(&mut self, element: &Win, areas: &[Rect]) -> Change {
        let Some(id) = self.id_of(element) else { return Change::Nothing };
        // One that went to full screen, or was zoomed to fill its screen, is set apart, and comes
        // back when it's back to normal, as GNOME sets maximized windows aside.
        let frame = element.frame();
        let full = element.is_full_screen();
        // Filling the screen as its tile does, as one window alone with no gap can, isn't zoomed.
        let tile = self.windows.get(&id).and_then(|w| w.tile);
        let fills = !self.mouse_down
            && frame.is_some_and(|f| fills_area(f, areas) && !tile.is_some_and(|t| self.layout.has_size(f, t.size())));
        // Snapped to a side or a corner, as macOS does once the window is let go. One in the tile
        // Gestos gave it, which can be a half too, isn't.
        let in_tile = |f: Rect| tile.is_some_and(|t| close(f.x, t.x) && close(f.y, t.y) && self.layout.has_size(f, t.size()));
        let snapped = !self.mouse_down && frame.is_some_and(|f| is_snapped(f, areas) && !in_tile(f));
        if self.windows.contains_key(&id) && !self.is_own_change(id) && (full || fills || snapped) {
            let window = self.leave(id).expect("tracked");
            let why = if full {
                Aside::FullScreen
            } else if fills {
                Aside::Maximized
            } else {
                Aside::Snapped
            };
            if let (Aside::Snapped, Some(frame)) = (why, frame) {
                self.snapped_at.insert(id, frame);
            }
            println!("gestos: Window {id} is {why:?}, and leaves the tiles until it's back.");
            self.apart.insert(0, (id, Apart { element: window.element, space: window.space, original: window.original, why, minimum: window.minimum }));
            return Change::Arrange;
        }
        if !self.windows.contains_key(&id) {
            let apart = self.apart.iter().find(|(apart, a)| *apart == id && a.why != Aside::ForRoom);
            // A snapped one only comes back when the user moves it, holding the button down or
            // with four fingers: its place changes, and not its size. Resizing it, clicking it, or
            // the small changes macOS and some apps make after snapping it keep it snapped, as
            // macOS keeps it.
            if apart.is_some_and(|(_, a)| a.why == Aside::Snapped) {
                let Some(frame) = frame else { return Change::Nothing };
                let last = self.snapped_at.get(&id).copied().unwrap_or(frame);
                // Compared with where it was a moment ago, as it's told about in small steps.
                let resized = !(close(frame.width, last.width) && close(frame.height, last.height));
                // Four fingers resizing one snapped right move its left edge, which macOS tells
                // as a move before it tells the new size: that isn't it moved away.
                let moved = self.mouse_down
                    && !self.resizing
                    && !resized
                    && !(close(frame.x, last.x) && close(frame.y, last.y));
                if !moved {
                    // Put somewhere else, as by an action that snaps it to the other half, it's
                    // still snapped, but the room it leaves isn't the same.
                    let shifted = !(close(frame.x, last.x) && close(frame.y, last.y));
                    self.snapped_at.insert(id, frame);
                    // Resized or put elsewhere, it leaves the others other room: they're tiled
                    // again in it, once it's let go.
                    if !resized && !shifted {
                        return Change::Nothing;
                    }
                    if self.mouse_down {
                        self.snapped_resized = true;
                        return Change::Nothing;
                    }
                    return Change::Arrange;
                }
                self.snapped_at.remove(&id);
                println!("gestos: Window {id} was moved away from its side.");
            }
            if apart.is_some() && !full && !fills && !snapped && !element.is_minimized() {
                return if self.window_shown(element) { Change::Arrange } else { Change::Nothing };
            }
            return Change::Nothing;
        }
        if self.is_own_change(id) {
            return Change::Check;
        }
        if self.mouse_down {
            if self.dragged.is_none() {
                self.start_drag(id);
            }
            return if self.dragged == Some(id) { Change::Drag } else { Change::Nothing };
        }
        Change::Check
    }

    /// A tiled window was snapped: it leaves the tiles where it is, and the others are tiled in
    /// the room it leaves.
    fn set_snapped_aside(&mut self, id: WindowId) {
        let Some(window) = self.leave(id) else { return };
        println!("gestos: Window {id} is snapped, and keeps its place until it's moved.");
        if let Some(frame) = window.element.frame() {
            self.snapped_at.insert(id, frame);
        }
        self.apart.insert(0, (id, Apart { element: window.element, space: window.space, original: window.original, why: Aside::Snapped, minimum: window.minimum }));
    }

    /// The user started moving or resizing a tiled window with the mouse. It becomes the one
    /// touched last, and one being moved gets its original size back, as on GNOME.
    fn start_drag(&mut self, id: WindowId) {
        self.dragged = Some(id);
        self.order.retain(|other| *other != id);
        self.order.insert(0, id);
        let pointer_x = self.pointer_x;
        let window = self.windows.get_mut(&id).expect("tracked");
        let (Some(frame), Some(tile)) = (window.element.frame(), window.tile) else { return };
        println!("gestos: Window {id} is being dragged.");
        let moving = self.layout.has_size(frame, tile.size()) && !self.resizing;
        if moving && !self.layout.has_size(frame, window.original.size()) {
            let restored = self.layout.restore_rect(frame, window.original.size(), pointer_x);
            window.asked_at = Some(Instant::now());
            window.element.set_frame(restored);
        }
    }

    pub fn mouse_pressed(&mut self, pointer_x: f64) {
        self.mouse_down = true;
        self.pointer_x = pointer_x;
    }

    /// The mouse was let go of. Where a dragged window was left becomes its own size and place.
    /// Returns whether a drag ended, or a snapped window was resized, which the tiles follow.
    pub fn mouse_released(&mut self) -> bool {
        self.mouse_down = false;
        self.resizing = false;
        let resized = std::mem::take(&mut self.snapped_resized);
        let Some(id) = self.dragged.take() else { return resized };
        if let Some(window) = self.windows.get_mut(&id) {
            if let Some(frame) = window.element.frame() {
                println!("gestos: Window {id} was left at {frame:?}.");
                window.original = frame;
                window.minimum = None;
            }
        }
        true
    }

    pub fn is_dragging(&self) -> bool {
        self.dragged.is_some()
    }

    /// Checks that tiled windows are where they were put, a moment after they changed, as the
    /// extension's `_checkTiles` does:
    /// - a bit smaller where it was put fills its tile as well as it can, as a terminal does;
    /// - one that stays bigger than a tile smaller than its own can't get that small, which the
    ///   others make room for;
    /// - one moved as it was keeps its place, at its own size, and the others make room for it;
    /// - one that keeps leaving its tile is put back a few times, then keeps what its app wants.
    ///
    /// Returns whether the tiles need arranging again.
    pub fn check(&mut self, areas: &[Rect]) -> bool {
        if !self.is_tiled_here() || self.dragged.is_some() {
            return false;
        }
        let now = Instant::now();
        let mut again = false;
        let mut touched = Vec::new();
        let mut snapped = Vec::new();
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in ids {
            let window = &self.windows[&id];
            let (Some(tile), Some(frame)) = (window.tile, window.element.frame()) else { continue };
            let Some(area) = area_of(tile, areas) else { continue };
            let original = window.original;
            if (frame.x - tile.x).abs() <= 1.0
                && (frame.y - tile.y).abs() <= 1.0
                && frame.width <= tile.width
                && frame.height <= tile.height
                && tile.width - frame.width < TILE_SLACK
                && tile.height - frame.height < TILE_SLACK
            {
                continue;
            }
            // Snapped to a side or a corner, as by Rectangle, which moves it as it's let go, while
            // Gestos still takes the changes for its own. Not a size its app wants.
            if is_snapped(frame, areas) {
                snapped.push(id);
                again = true;
                continue;
            }
            let wider = frame.width > tile.width + 1.0;
            let taller = frame.height > tile.height + 1.0;
            if (wider || taller) && tile.width < original.width + 1.0 && tile.height < original.height + 1.0 {
                let known = window.minimum.unwrap_or(Size { width: 0.0, height: 0.0 });
                let minimum = self.layout.fit_size(
                    Size {
                        width: known.width.max(if wider { frame.width } else { 0.0 }),
                        height: known.height.max(if taller { frame.height } else { 0.0 }),
                    },
                    area.size(),
                );
                if Some(minimum) != window.minimum {
                    println!("gestos: Window {id} can't get smaller than {minimum:?}.");
                    self.windows.get_mut(&id).expect("listed").minimum = Some(minimum);
                    again = true;
                    continue;
                }
            }
            let moved = (frame.x - tile.x).abs() > 1.0 || (frame.y - tile.y).abs() > 1.0;
            let sized = self.layout.has_size(frame, tile.size());
            if !moved && sized {
                continue;
            }
            // Moved as it was: the user put it there, so it stays, at its own size as far as it
            // fits, and the others make room for it.
            if sized {
                let size = self.layout.fit_size(original.size(), area.size());
                let placed = self.layout.keep_inside(Rect::new(frame.x, frame.y, size.width, size.height), area);
                println!("gestos: Window {id} was moved to {frame:?}; it keeps its place.");
                let window = self.windows.get_mut(&id).expect("listed");
                window.original = placed;
                window.returns.clear();
                touched.push(id);
                again = true;
                continue;
            }
            let window = self.windows.get_mut(&id).expect("listed");
            window.returns.retain(|at| now.duration_since(*at) < TILE_RETURN_PERIOD);
            if window.returns.len() >= MAX_TILE_RETURNS {
                if !self.layout.has_size(frame, original.size()) || moved {
                    println!("gestos: Window {id} keeps {frame:?}, as its app wants.");
                    window.original = frame;
                    window.returns.clear();
                    again = true;
                }
                continue;
            }
            window.returns.push(now);
            window.asked_at = Some(now);
            window.element.set_frame(tile);
        }
        for id in snapped {
            self.set_snapped_aside(id);
        }
        for id in touched {
            self.order.retain(|other| *other != id);
            self.order.insert(0, id);
        }
        again
    }

    /// Before Gestos closes a tiled window, or makes it full screen or zooms it, it gets its own
    /// size back, so its app saves that one, as GNOME does before closing or maximizing. Returns
    /// whether it was tiled.
    pub fn give_back_size(&mut self, id: WindowId, why: Before, areas: &[Rect]) -> bool {
        if !self.windows.contains_key(&id) {
            return false;
        }
        self.forget_given(id);
        let window = self.leave(id).expect("tiled");
        window.element.set_frame(self.restored(window.original, areas));
        match why {
            Before::Close => {
                self.closing.insert(id, Instant::now());
            }
            Before::FullScreen | Before::Zoom => {
                let why = if why == Before::FullScreen { Aside::FullScreen } else { Aside::Maximized };
                self.apart.insert(0, (id, Apart { element: window.element, space: window.space, original: window.original, why, minimum: window.minimum }));
            }
        }
        true
    }
}

/// What a window gets its own size back before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Before {
    Close,
    FullScreen,
    Zoom,
}

/// Whether a window fills the room on its screen, as a zoomed or maximized one does.
fn fills_area(frame: Rect, areas: &[Rect]) -> bool {
    area_of(frame, areas).is_some_and(|area| {
        (frame.x - area.x).abs() <= 2.0
            && (frame.y - area.y).abs() <= 2.0
            && (frame.width - area.width).abs() <= 2.0
            && (frame.height - area.height).abs() <= 2.0
    })
}

/// How far a snapped window's edges may be from the half or quarter of its screen, for the margins
/// macOS 15 can leave around tiled windows.
const SNAP_MARGIN: f64 = 12.0;

/// Whether a window covers half or a quarter of its screen's room, as one snapped to a side or a
/// corner does. macOS doesn't tell, so it's found by its place and size.
fn is_snapped(frame: Rect, areas: &[Rect]) -> bool {
    let Some(area) = area_of(frame, areas) else { return false };
    let (half_width, half_height) = (area.width / 2.0, area.height / 2.0);
    let mut spots = Vec::new();
    for (x, width) in [(area.x, half_width), (area.x + half_width, half_width), (area.x, area.width)] {
        for (y, height) in [(area.y, half_height), (area.y + half_height, half_height), (area.y, area.height)] {
            // The whole screen is maximized, not snapped.
            if width < area.width || height < area.height {
                spots.push(Rect::new(x, y, width, height));
            }
        }
    }
    let near = |a: f64, b: f64| (a - b).abs() <= SNAP_MARGIN;
    spots.iter().any(|spot| {
        near(frame.x, spot.x)
            && near(frame.y, spot.y)
            && near(frame.x + frame.width, spot.x + spot.width)
            && near(frame.y + frame.height, spot.y + spot.height)
    })
}

/// Which side of its screen a window is snapped to: `Some(true)` on the left, `Some(false)` on the
/// right. It's as high as the screen's room and against one side, as on a half, or narrower or
/// wider once it's been resized there.
pub fn snapped_side(frame: Rect, areas: &[Rect]) -> Option<bool> {
    let area = area_of(frame, areas)?;
    let near = |a: f64, b: f64| (a - b).abs() <= SNAP_MARGIN;
    if !near(frame.y, area.y) || !near(frame.y + frame.height, area.y + area.height) {
        return None;
    }
    let (left, right) = (near(frame.x, area.x), near(frame.x + frame.width, area.x + area.width));
    match (left, right) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// What a window's change calls for.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Nothing,
    /// Check the tiles in a moment, when the change has settled.
    Check,
    /// Arrange the others around the dragged window.
    Drag,
    Arrange,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_window_snapped_to_a_side_or_a_corner() {
        let areas = [Rect::new(0.0, 25.0, 1440.0, 875.0)];
        // Halves and quarters, without margins and with them.
        assert!(is_snapped(Rect::new(0.0, 25.0, 720.0, 875.0), &areas));
        assert!(is_snapped(Rect::new(720.0, 25.0, 720.0, 875.0), &areas));
        assert!(is_snapped(Rect::new(0.0, 25.0, 1440.0, 437.5), &areas));
        assert!(is_snapped(Rect::new(720.0, 462.5, 720.0, 437.5), &areas));
        assert!(is_snapped(Rect::new(8.0, 33.0, 704.0, 859.0), &areas));
        // The whole screen is maximized, and a window anywhere else is neither.
        assert!(!is_snapped(Rect::new(0.0, 25.0, 1440.0, 875.0), &areas));
        assert!(!is_snapped(Rect::new(100.0, 100.0, 720.0, 600.0), &areas));
        assert!(!is_snapped(Rect::new(0.0, 25.0, 900.0, 875.0), &areas));
    }

    #[test]
    fn tells_which_side_a_window_is_snapped_to() {
        let areas = [Rect::new(0.0, 25.0, 1440.0, 875.0)];
        assert_eq!(snapped_side(Rect::new(0.0, 25.0, 720.0, 875.0), &areas), Some(true));
        assert_eq!(snapped_side(Rect::new(728.0, 33.0, 704.0, 859.0), &areas), Some(false));
        // Resized at its free edge, it's still on its side.
        assert_eq!(snapped_side(Rect::new(0.0, 25.0, 500.0, 875.0), &areas), Some(true));
        // A quarter, the whole width, or anything else, isn't on a side.
        assert_eq!(snapped_side(Rect::new(0.0, 25.0, 720.0, 437.5), &areas), None);
        assert_eq!(snapped_side(Rect::new(0.0, 25.0, 1440.0, 875.0), &areas), None);
        assert_eq!(snapped_side(Rect::new(100.0, 100.0, 720.0, 600.0), &areas), None);
    }

    #[test]
    fn tells_a_window_that_fills_its_screen() {
        let areas = [Rect::new(0.0, 25.0, 1440.0, 875.0)];
        assert!(fills_area(Rect::new(0.0, 25.0, 1440.0, 875.0), &areas));
        assert!(fills_area(Rect::new(1.0, 26.0, 1439.0, 874.0), &areas));
        assert!(!fills_area(Rect::new(0.0, 25.0, 720.0, 875.0), &areas));
    }

    #[test]
    fn finds_the_screen_a_window_is_mostly_on() {
        let main = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let right = Rect::new(1440.0, 0.0, 1920.0, 1080.0);
        let areas = [main, right];
        assert_eq!(area_of(Rect::new(1300.0, 100.0, 600.0, 400.0), &areas), Some(right));
        assert_eq!(area_of(Rect::new(100.0, 100.0, 600.0, 400.0), &areas), Some(main));
        // One off every screen goes to the main one.
        assert_eq!(area_of(Rect::new(-5000.0, 0.0, 100.0, 100.0), &areas), Some(main));
        assert_eq!(area_of(Rect::new(0.0, 0.0, 100.0, 100.0), &[]), None);
    }
}
