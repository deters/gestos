//! Action wheels: up to eight actions around the pointer, one in each direction, that a gesture
//! opens. Moving the pointer toward one picks it, and a click of the gesture button runs it, or, if
//! the user chose that, moving past the wheel's edge there. A slot can also open another wheel, for
//! more than eight.
//!
//! Gestos comes with wheels of its own. The user's changes to them are kept slot by slot, so that a
//! slot they didn't change follows what Gestos offers in a later version, and one they did keeps
//! their choice. Wheels the user makes are kept apart from those.

use crate::config::ActionType;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The eight directions, clockwise from up, as the configuration names them. A slot's index is its
/// place here.
pub const DIRECTIONS: [&str; 8] = ["n", "ne", "e", "se", "s", "sw", "w", "nw"];

/// The directions' names, as the app shows them.
pub const DIRECTION_NAMES: [&str; 8] =
    ["Up", "Up Right", "Right", "Down Right", "Down", "Down Left", "Left", "Up Left"];

/// How far from the center, at 96 DPI, the pointer has to move before a slot is picked. Closer,
/// nothing is, and a click there closes the wheel.
pub const DEAD_ZONE: f64 = 28.0;

/// How long a wheel waits for a click before it closes by itself.
pub const CLOSE_AFTER_WITH_CLICK_MILLIS: u32 = 30_000;
/// How long a wheel stays open with Swipe, where no click ends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SwipeTimeout {
    Fast,
    #[default]
    Normal,
    Slow,
}

impl SwipeTimeout {
    pub const ALL: [SwipeTimeout; 3] = [SwipeTimeout::Fast, SwipeTimeout::Normal, SwipeTimeout::Slow];

    pub fn name(self) -> &'static str {
        match self {
            SwipeTimeout::Fast => "Fast",
            SwipeTimeout::Normal => "Normal",
            SwipeTimeout::Slow => "Slow",
        }
    }

    pub fn millis(self) -> u32 {
        match self {
            SwipeTimeout::Fast => 1_000,
            SwipeTimeout::Normal => 2_000,
            SwipeTimeout::Slow => 4_000,
        }
    }

    fn is_normal(&self) -> bool {
        *self == SwipeTimeout::Normal
    }
}

/// The actions in a wheel's eight slots, by direction. An empty slot is None.
pub type Slots = [Option<ActionType>; 8];

/// A wheel as it is used: Gestos's own with the user's changes, or one of the user's.
#[derive(Debug, Clone, PartialEq)]
pub struct Wheel {
    pub id: String,
    pub name: String,
    pub slots: Slots,
    /// Whether it comes with Gestos, rather than being one the user made.
    pub built_in: bool,
}

/// What the user changed and made, as the configuration keeps it. Actions are written as gestures'
/// are, and an empty slot as an empty text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WheelSettings {
    /// The slots changed in Gestos's own wheels, by the wheel's ID, then by direction.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub changed: BTreeMap<String, BTreeMap<String, String>>,
    /// The wheels the user made, in the order they were made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<OwnWheel>,
    /// Whether moving the pointer past the wheel's edge runs the action there, without a click:
    /// "Swipe", rather than "Click", in Settings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub swipe: bool,
    /// How long a wheel stays open with Swipe. Only written when it isn't the usual time.
    #[serde(default, skip_serializing_if = "SwipeTimeout::is_normal")]
    pub swipe_timeout: SwipeTimeout,
}

/// A wheel the user made.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnWheel {
    pub id: String,
    pub name: String,
    /// The actions by direction. A direction not here is empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub slots: BTreeMap<String, String>,
}

fn parse_slot(text: &str) -> Option<ActionType> {
    if text.trim().is_empty() {
        None
    } else {
        ActionType::from_string(text)
    }
}

fn slot_text(action: &Option<ActionType>) -> String {
    action.as_ref().map(ToString::to_string).unwrap_or_default()
}

impl WheelSettings {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.own.is_empty() && !self.swipe && self.swipe_timeout.is_normal()
    }

    /// How long a wheel opened now stays open without an action, in milliseconds.
    pub fn close_after_millis(&self) -> u32 {
        if self.swipe { self.swipe_timeout.millis() } else { CLOSE_AFTER_WITH_CLICK_MILLIS }
    }

    /// Every wheel, Gestos's own first, with the user's changes, then the user's own.
    pub fn wheels(&self) -> Vec<Wheel> {
        let mut wheels: Vec<Wheel> = built_in_wheels().into_iter().map(|wheel| self.with_changes(wheel)).collect();
        wheels.extend(self.own.iter().map(|own| {
            let mut slots: Slots = Default::default();
            for (index, direction) in DIRECTIONS.iter().enumerate() {
                slots[index] = own.slots.get(*direction).and_then(|text| parse_slot(text));
            }
            Wheel { id: own.id.clone(), name: own.name.clone(), slots, built_in: false }
        }));
        wheels
    }

    /// The wheel with this ID, as it's used.
    pub fn find(&self, id: &str) -> Option<Wheel> {
        self.wheels().into_iter().find(|wheel| wheel.id == id)
    }

    fn with_changes(&self, mut wheel: Wheel) -> Wheel {
        if let Some(changed) = self.changed.get(&wheel.id) {
            for (index, direction) in DIRECTIONS.iter().enumerate() {
                if let Some(text) = changed.get(*direction) {
                    wheel.slots[index] = parse_slot(text);
                }
            }
        }
        wheel
    }

    /// Whether the user changed this slot of one of Gestos's own wheels.
    pub fn is_changed(&self, wheel_id: &str, slot: usize) -> bool {
        self.changed.get(wheel_id).is_some_and(|changed| changed.contains_key(DIRECTIONS[slot]))
    }

    /// Whether the user changed any slot of this wheel of Gestos's.
    pub fn wheel_is_changed(&self, wheel_id: &str) -> bool {
        self.changed.get(wheel_id).is_some_and(|changed| !changed.is_empty())
    }

    /// Puts an action in a slot, or empties it. In one of Gestos's own wheels, choosing what it
    /// does there anyway is the same as restoring it, so it follows Gestos again.
    pub fn set_slot(&mut self, wheel_id: &str, slot: usize, action: Option<ActionType>) {
        let direction = DIRECTIONS[slot].to_string();
        if let Some(own) = self.own.iter_mut().find(|own| own.id == wheel_id) {
            match action {
                Some(action) => own.slots.insert(direction, action.to_string()),
                None => own.slots.remove(&direction),
            };
            return;
        }
        let Some(original) = built_in_wheels().into_iter().find(|wheel| wheel.id == wheel_id) else { return };
        if original.slots[slot] == action {
            self.restore_slot(wheel_id, slot);
        } else {
            self.changed.entry(wheel_id.to_string()).or_default().insert(direction, slot_text(&action));
        }
    }

    /// Makes a slot of one of Gestos's wheels do what Gestos has there.
    pub fn restore_slot(&mut self, wheel_id: &str, slot: usize) {
        if let Some(changed) = self.changed.get_mut(wheel_id) {
            changed.remove(DIRECTIONS[slot]);
            if changed.is_empty() {
                self.changed.remove(wheel_id);
            }
        }
    }

    /// Makes every slot of one of Gestos's wheels do what Gestos has there.
    pub fn restore_wheel(&mut self, wheel_id: &str) {
        self.changed.remove(wheel_id);
    }

    /// Makes a new, empty wheel of the user's, and gives its ID.
    pub fn add_own(&mut self, name: &str) -> String {
        let id = crate::config::generate_unique_id();
        self.own.push(OwnWheel { id: id.clone(), name: name.to_string(), slots: BTreeMap::new() });
        id
    }

    pub fn rename_own(&mut self, wheel_id: &str, name: &str) {
        if let Some(own) = self.own.iter_mut().find(|own| own.id == wheel_id) {
            own.name = name.to_string();
        }
    }

    /// Removes a wheel of the user's. Slots of other wheels that opened it are emptied.
    pub fn remove_own(&mut self, wheel_id: &str) {
        self.own.retain(|own| own.id != wheel_id);
        let opens_it = |text: &String| parse_slot(text) == Some(ActionType::OpenActionWheel(wheel_id.to_string()));
        for own in &mut self.own {
            own.slots.retain(|_, text| !opens_it(text));
        }
        for changed in self.changed.values_mut() {
            for text in changed.values_mut() {
                if opens_it(text) {
                    text.clear();
                }
            }
        }
    }

    /// A name for a new wheel that no other wheel has.
    pub fn new_wheel_name(&self) -> String {
        let names: Vec<String> = self.wheels().into_iter().map(|wheel| wheel.name).collect();
        (1..)
            .map(|n| if n == 1 { "My Wheel".to_string() } else { format!("My Wheel {n}") })
            .find(|name| !names.contains(name))
            .unwrap_or_default()
    }
}

/// The wheels as the configuration last loaded or saved has them.
static CURRENT: Mutex<Option<WheelSettings>> = Mutex::new(None);

/// Makes these the wheels that are opened, and that actions opening them are described with.
pub fn set_current(settings: &WheelSettings) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(settings.clone());
}

/// The wheels as the configuration last loaded or saved has them.
pub fn current() -> WheelSettings {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// A wheel's name by its ID: one of Gestos's, or one of the user's.
pub fn wheel_name(id: &str) -> Option<String> {
    BUILT_IN.iter().find(|(built_in, _)| *built_in == id).map(|(_, name)| name.to_string()).or_else(|| {
        let current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        current.as_ref()?.own.iter().find(|own| own.id == id).map(|own| own.name.clone())
    })
}

/// What a wheel is called where it isn't clear that it's one: "Media Wheel", but "My Wheel" as it is.
pub fn wheel_title(name: &str) -> String {
    if name.to_lowercase().split_whitespace().any(|word| word == "wheel") {
        name.to_string()
    } else {
        format!("{name} Wheel")
    }
}

/// Gestos's own wheels, by ID and name, in the order they're shown.
pub const BUILT_IN: [(&str, &str); 7] = [
    ("window", "Window"),
    ("media", "Media"),
    ("workspaces", "Workspaces"),
    ("browser", "Web Browser"),
    ("editing", "Editing"),
    ("apps", "Apps"),
    ("system", "System"),
];

/// A shortcut, written as on Linux. On a Mac, Command takes Control's place, as Copy is ⌘C, and
/// going back and forward is ⌘[ and ⌘].
fn keys(keys: &str) -> Option<ActionType> {
    Some(ActionType::Keypress(for_this_system(keys)))
}

fn for_this_system(keys: &str) -> String {
    if !cfg!(target_os = "macos") {
        return keys.to_string();
    }
    match keys {
        "Alt+Left" => "Super+bracketleft".to_string(),
        "Alt+Right" => "Super+bracketright".to_string(),
        _ => keys.replace("Control", "Super"),
    }
}

/// Putting the window on one half of the screen: the Mac's own action, or the shortcut most Linux
/// desktops have for it.
fn half(left: bool) -> Option<ActionType> {
    if cfg!(target_os = "macos") {
        Some(ActionType::Mac(if left { "left-half" } else { "right-half" }.to_string()))
    } else {
        keys(if left { "Super+Left" } else { "Super+Right" })
    }
}

/// The app that opens text files, which is what Gestos offers as the text editor. None when there
/// isn't one.
fn text_editor() -> Option<ActionType> {
    // Looked up once, as the wheels are read often.
    static EDITOR: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let id = EDITOR.get_or_init(|| {
        #[cfg(target_os = "linux")]
        {
            use gio::prelude::AppInfoExt;
            let app = gio::AppInfo::default_for_type("text/plain", false)?;
            Some(app.id()?.trim_end_matches(".desktop").to_string())
        }
        // Every Mac has TextEdit.
        #[cfg(target_os = "macos")]
        {
            Some("com.apple.TextEdit".to_string())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        None
    });
    id.clone().map(|id| ActionType::Keyboard(vec![crate::key_steps::KeyStep::Open(id)]))
}

/// Moving the window to the workspace beside it has no action of Gestos's own, so it's the
/// desktop's: GNOME's shortcut, or KDE's. Elsewhere the slot is empty.
fn move_window(left: bool) -> Option<ActionType> {
    match crate::config::get_environment_suffix() {
        Some("gnome") => Some(ActionType::Gnome(
            if left { "move-to-workspace-left" } else { "move-to-workspace-right" }.to_string(),
        )),
        Some("kde") => Some(ActionType::Kde(
            "kwin".to_string(),
            if left { "Window One Desktop to the Left" } else { "Window One Desktop to the Right" }.to_string(),
        )),
        _ => None,
    }
}

/// Gestos's own wheels as it offers them, before the user's changes. Some slots depend on the
/// desktop and on the apps installed, and are empty where there's nothing for them.
pub fn built_in_wheels() -> Vec<Wheel> {
    use ActionType::*;
    let wheel = |id: &str, slots: Slots| Wheel {
        id: id.to_string(),
        name: wheel_name(id).unwrap_or_default(),
        slots,
        built_in: true,
    };
    vec![
        wheel("window", [
            Some(ToggleMaximized),
            Some(Kill),
            half(false),
            None,
            Some(Iconify),
            Some(OpenActionWheel("media".to_string())),
            half(true),
            Some(ToggleFullscreen),
        ]),
        wheel("media", [
            Some(MediaPlay),
            Some(VolumeUp),
            Some(MediaNext),
            Some(VolumeDown),
            Some(VolumeMute),
            None,
            Some(MediaPrev),
            None,
        ]),
        wheel("workspaces", [
            Some(ShowOverview),
            None,
            Some(WorkspaceRight),
            move_window(false),
            Some(ShowAppGrid),
            move_window(true),
            Some(WorkspaceLeft),
            None,
        ]),
        wheel("browser", [
            keys("Control+T"),
            keys("Control+R"),
            keys("Alt+Right"),
            None,
            keys("Control+W"),
            keys("Shift+Control+T"),
            keys("Alt+Left"),
            None,
        ]),
        wheel("editing", [
            keys("Control+C"),
            keys("Control+X"),
            keys("Shift+Control+Z"),
            keys("Control+A"),
            keys("Control+V"),
            None,
            keys("Control+Z"),
            None,
        ]),
        wheel("apps", [
            Some(Terminal),
            Some(Calculator),
            Some(Www),
            None,
            Some(Home),
            None,
            text_editor(),
            None,
        ]),
        wheel("system", [
            Some(Screenshot),
            Some(ScreenshotArea),
            Some(WheelSlider(crate::slider::SliderTarget::Brightness)),
            None,
            Some(LockScreen),
            None,
            Some(ControlCenter),
            Some(ScreenshotWindow),
        ]),
    ]
}

/// The names of shortcuts Gestos's wheels use, which say more in a wheel than their keys.
const SHORTCUT_NAMES: &[(&str, &str)] = &[
    ("Control+T", "New Tab"),
    ("Control+W", "Close Tab"),
    ("Shift+Control+T", "Reopen Closed Tab"),
    ("Control+R", "Reload"),
    ("Alt+Left", "Back"),
    ("Alt+Right", "Forward"),
    ("Control+C", "Copy"),
    ("Control+X", "Cut"),
    ("Control+V", "Paste"),
    ("Control+Z", "Undo"),
    ("Shift+Control+Z", "Redo"),
    ("Control+A", "Select All"),
    ("Super+Left", "Left Half"),
    ("Super+Right", "Right Half"),
];

/// Whether two shortcuts are the same keys, whatever order their modifiers are written in. As
/// `app_shortcuts` has it, which Gestos for macOS doesn't build.
fn same_keys(a: &str, b: &str) -> bool {
    let keys = |shortcut: &str| {
        let mut keys: Vec<String> = shortcut.split('+').map(str::to_lowercase).collect();
        keys.sort();
        keys
    };
    keys(a) == keys(b)
}

/// What a slot is called in the wheel: short, as there's little room.
pub fn slot_label(action: &ActionType) -> String {
    match action {
        ActionType::Keypress(keys) => SHORTCUT_NAMES
            .iter()
            .find(|(known, _)| same_keys(&for_this_system(known), keys))
            .map(|(_, name)| name.to_string())
            .unwrap_or_else(|| if cfg!(target_os = "macos") { keys.replace("Super", "⌘") } else { keys.replace("Control", "Ctrl") }),
        ActionType::Keyboard(steps) => match steps.as_slice() {
            [crate::key_steps::KeyStep::Open(app)] => crate::key_steps::installed_apps()
                .into_iter()
                .find(|(_, id)| id == app)
                .map(|(name, _)| name)
                .unwrap_or_else(|| app.rsplit('.').next().unwrap_or(app).to_string()),
            _ => action.get_description(),
        },
        ActionType::OpenActionWheel(id) => wheel_name(id).unwrap_or_else(|| id.clone()),
        ActionType::Gnome(key) => match key.as_str() {
            "move-to-workspace-left" => "Move Window Left".to_string(),
            "move-to-workspace-right" => "Move Window Right".to_string(),
            _ => action.get_description(),
        },
        ActionType::Kde(_, shortcut) => shortcut.clone(),
        ActionType::ToggleMaximized | ActionType::Maximize => "Maximize".to_string(),
        ActionType::Kill => "Close".to_string(),
        ActionType::Iconify => "Minimize".to_string(),
        ActionType::Mac(key) if key == "left-half" => "Left Half".to_string(),
        ActionType::Mac(key) if key == "right-half" => "Right Half".to_string(),
        ActionType::ToggleFullscreen => "Fullscreen".to_string(),
        _ => action.get_description(),
    }
}

/// The slot the pointer picks, at this distance from the center, at 96 DPI: none near the center,
/// and otherwise the direction it's closest to.
pub fn slot_at(dx: f64, dy: f64, dead_zone: f64) -> Option<usize> {
    if dx.hypot(dy) < dead_zone {
        return None;
    }
    // Clockwise from up, with y growing downward as on the screen.
    let angle = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
    Some(((angle / 45.0).round() as usize) % 8)
}

/// Where a slot's middle is, from the center, at a distance: up is negative y.
pub fn slot_offset(slot: usize, distance: f64) -> (f64, f64) {
    let angle = (slot as f64 * 45.0).to_radians();
    (distance * angle.sin(), -distance * angle.cos())
}

/// Tells when the pointer moves out past the wheel's edge, which runs the action there when wheels
/// work without a click. It has to be in the middle first: near the screen's edge the wheel can
/// open away from the pointer, and that isn't the user choosing anything.
#[derive(Debug, Default)]
pub struct EdgeCrossing {
    from_middle: bool,
}

impl EdgeCrossing {
    /// The pointer is this far from the center of a wheel with this radius. Gives the slot it
    /// went out through, once, until it's been in the middle again.
    pub fn moved(&mut self, (dx, dy): (f64, f64), radius: f64) -> Option<usize> {
        let distance = dx.hypot(dy);
        if distance < DEAD_ZONE {
            self.from_middle = true;
            return None;
        }
        if distance < radius {
            return None;
        }
        self.left().then(|| slot_at(dx, dy, DEAD_ZONE)).flatten()
    }

    /// The pointer went where it can't be followed, which is past the edge too. Whether it had
    /// been in the middle.
    pub fn left(&mut self) -> bool {
        std::mem::take(&mut self.from_middle)
    }
}

/// A slot as the wheel shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShownSlot {
    pub label: String,
    pub icon: String,
    /// Whether it opens another wheel.
    pub opens_wheel: bool,
}

/// What a wheel shows, slot by slot, for whatever draws it.
pub fn shown_slots(wheel: &Wheel) -> Vec<Option<ShownSlot>> {
    wheel
        .slots
        .iter()
        .map(|slot| {
            slot.as_ref().map(|action| ShownSlot {
                label: slot_label(action),
                icon: action.get_icon_name().to_string(),
                opens_wheel: matches!(action, ActionType::OpenActionWheel(_)),
            })
        })
        .collect()
}

/// A wheel to show, as the daemon passes it to the app's window that shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShownWheel {
    pub name: String,
    pub slots: Vec<Option<ShownSlot>>,
    /// Whether moving past its edge runs the action there, without a click.
    pub swipe: bool,
    /// How long it stays open without an action, in milliseconds.
    pub close_after_ms: u32,
}

impl ShownWheel {
    pub fn of(wheel: &Wheel, settings: &WheelSettings) -> Self {
        ShownWheel {
            name: wheel.name.clone(),
            slots: shown_slots(wheel),
            swipe: settings.swipe,
            close_after_ms: settings.close_after_millis(),
        }
    }
}

/// The slot picked, from the output of the window that shows a wheel. None means it was closed.
/// It's on the last line, after what the app logs as it starts.
pub fn parse_choice(output: &str) -> Option<usize> {
    output.lines().last()?.trim().parse::<usize>().ok().filter(|slot| *slot < 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_go_clockwise_from_up() {
        assert_eq!(slot_at(0.0, -100.0, DEAD_ZONE), Some(0));
        assert_eq!(slot_at(100.0, -100.0, DEAD_ZONE), Some(1));
        assert_eq!(slot_at(100.0, 0.0, DEAD_ZONE), Some(2));
        assert_eq!(slot_at(100.0, 100.0, DEAD_ZONE), Some(3));
        assert_eq!(slot_at(0.0, 100.0, DEAD_ZONE), Some(4));
        assert_eq!(slot_at(-100.0, 100.0, DEAD_ZONE), Some(5));
        assert_eq!(slot_at(-100.0, 0.0, DEAD_ZONE), Some(6));
        assert_eq!(slot_at(-100.0, -100.0, DEAD_ZONE), Some(7));
        // Just left of up is still up.
        assert_eq!(slot_at(-10.0, -100.0, DEAD_ZONE), Some(0));
    }

    #[test]
    fn the_center_picks_nothing() {
        assert_eq!(slot_at(0.0, 0.0, DEAD_ZONE), None);
        assert_eq!(slot_at(10.0, -10.0, DEAD_ZONE), None);
    }

    #[test]
    fn going_out_past_the_edge_gives_the_slot_once() {
        let edge = 150.0;
        let mut crossing = EdgeCrossing::default();
        assert_eq!(crossing.moved((0.0, 5.0), edge), None);
        assert_eq!(crossing.moved((140.0, 0.0), edge), None);
        assert_eq!(crossing.moved((155.0, 0.0), edge), Some(2));
        // Going around outside runs nothing more.
        assert_eq!(crossing.moved((0.0, 160.0), edge), None);
        crossing.moved((0.0, 0.0), edge);
        assert_eq!(crossing.moved((0.0, 160.0), edge), Some(4));
    }

    #[test]
    fn a_pointer_that_starts_outside_the_middle_runs_nothing() {
        let mut crossing = EdgeCrossing::default();
        assert_eq!(crossing.moved((-240.0, 0.0), 150.0), None);
        assert_eq!(crossing.moved((-60.0, 0.0), 150.0), None);
        assert_eq!(crossing.moved((-240.0, 0.0), 150.0), None);
        assert!(!crossing.left());
    }

    #[test]
    fn how_wheels_work_is_kept_and_only_written_when_changed() {
        let mut settings = WheelSettings::default();
        settings.swipe_timeout = SwipeTimeout::Fast;
        // The timeout is only for Swipe.
        assert_eq!(settings.close_after_millis(), CLOSE_AFTER_WITH_CLICK_MILLIS);
        settings.swipe = true;
        assert_eq!(settings.close_after_millis(), 1_000);
        assert!(!settings.is_empty());
        let text = serde_yaml::to_string(&settings).unwrap();
        assert!(text.contains("swipe_timeout: fast"));
        assert_eq!(serde_yaml::from_str::<WheelSettings>(&text).unwrap(), settings);
        settings.swipe = false;
        settings.swipe_timeout = SwipeTimeout::Normal;
        assert!(settings.is_empty());
    }

    #[test]
    fn offsets_match_directions() {
        for slot in 0..8 {
            let (dx, dy) = slot_offset(slot, 100.0);
            assert_eq!(slot_at(dx, dy, DEAD_ZONE), Some(slot));
        }
    }

    #[test]
    fn built_in_wheels_have_names_and_open_known_wheels() {
        let wheels = built_in_wheels();
        assert_eq!(wheels.len(), BUILT_IN.len());
        for wheel in &wheels {
            assert!(!wheel.name.is_empty());
            for action in wheel.slots.iter().flatten() {
                if let ActionType::OpenActionWheel(id) = action {
                    assert!(wheel_name(id).is_some(), "{id}");
                }
            }
        }
    }

    #[test]
    fn unchanged_slots_follow_gestos() {
        let mut settings = WheelSettings::default();
        settings.set_slot("window", 1, Some(ActionType::LockScreen));
        let window = settings.find("window").unwrap();
        assert_eq!(window.slots[1], Some(ActionType::LockScreen));
        assert_eq!(window.slots[0], Some(ActionType::ToggleMaximized));
        assert!(settings.is_changed("window", 1));
        assert!(!settings.is_changed("window", 0));
    }

    #[test]
    fn an_emptied_slot_stays_empty() {
        let mut settings = WheelSettings::default();
        settings.set_slot("window", 0, None);
        assert_eq!(settings.find("window").unwrap().slots[0], None);
        assert!(settings.is_changed("window", 0));
    }

    #[test]
    fn choosing_the_default_restores_it() {
        let mut settings = WheelSettings::default();
        settings.set_slot("window", 1, Some(ActionType::LockScreen));
        settings.set_slot("window", 1, Some(ActionType::Kill));
        assert!(!settings.is_changed("window", 1));
        assert!(settings.is_empty());
    }

    #[test]
    fn restoring_a_wheel_drops_its_changes() {
        let mut settings = WheelSettings::default();
        settings.set_slot("media", 0, None);
        settings.set_slot("media", 2, Some(ActionType::LockScreen));
        assert!(settings.wheel_is_changed("media"));
        settings.restore_wheel("media");
        assert!(!settings.wheel_is_changed("media"));
        assert_eq!(settings.find("media").unwrap().slots[0], Some(ActionType::MediaPlay));
    }

    #[test]
    fn own_wheels_keep_their_slots() {
        let mut settings = WheelSettings::default();
        let id = settings.add_own("Coding");
        settings.set_slot(&id, 3, Some(ActionType::Keypress("Control+S".to_string())));
        let wheel = settings.find(&id).unwrap();
        assert!(!wheel.built_in);
        assert_eq!(wheel.name, "Coding");
        assert_eq!(wheel.slots[3], Some(ActionType::Keypress("Control+S".to_string())));
        assert_eq!(wheel.slots.iter().flatten().count(), 1);
    }

    #[test]
    fn removing_a_wheel_empties_slots_that_open_it() {
        let mut settings = WheelSettings::default();
        let id = settings.add_own("Coding");
        let other = settings.add_own("Other");
        settings.set_slot(&other, 0, Some(ActionType::OpenActionWheel(id.clone())));
        settings.set_slot("window", 0, Some(ActionType::OpenActionWheel(id.clone())));
        settings.remove_own(&id);
        assert!(settings.find(&id).is_none());
        assert_eq!(settings.find(&other).unwrap().slots[0], None);
        assert_eq!(settings.find("window").unwrap().slots[0], None);
    }

    #[test]
    fn settings_survive_yaml() {
        let mut settings = WheelSettings::default();
        settings.set_slot("window", 1, Some(ActionType::Keypress("Control+Q".to_string())));
        settings.set_slot("window", 3, None);
        let id = settings.add_own("Coding");
        settings.set_slot(&id, 0, Some(ActionType::OpenActionWheel("media".to_string())));
        let text = serde_yaml::to_string(&settings).unwrap();
        let read: WheelSettings = serde_yaml::from_str(&text).unwrap();
        assert_eq!(read, settings);
        assert_eq!(read.find(&id).unwrap().slots[0], Some(ActionType::OpenActionWheel("media".to_string())));
    }

    #[test]
    fn new_names_are_unique() {
        let mut settings = WheelSettings::default();
        assert_eq!(settings.new_wheel_name(), "My Wheel");
        settings.add_own("My Wheel");
        assert_eq!(settings.new_wheel_name(), "My Wheel 2");
    }

    #[test]
    fn a_wheels_title_says_wheel_once() {
        assert_eq!(wheel_title("Media"), "Media Wheel");
        assert_eq!(wheel_title("My Wheel 2"), "My Wheel 2");
        assert_eq!(wheel_title("Wheels of Steel"), "Wheels of Steel Wheel");
    }

    #[test]
    fn slots_are_named_shortly() {
        assert_eq!(slot_label(&ActionType::Keypress(for_this_system("Shift+Control+T").to_string())), "Reopen Closed Tab");
        let control = if cfg!(target_os = "macos") { "Control" } else { "Ctrl" };
        assert_eq!(slot_label(&ActionType::Keypress("Control+Alt+K".to_string())), format!("{control}+Alt+K"));
        assert_eq!(slot_label(&ActionType::OpenActionWheel("media".to_string())), "Media");
    }

    #[test]
    fn choices_are_read_back() {
        assert_eq!(parse_choice("3\n"), Some(3));
        assert_eq!(parse_choice("gestos: Started as an action wheel, PID 7.\n3\n"), Some(3));
        assert_eq!(parse_choice("8"), None);
        assert_eq!(parse_choice(""), None);
    }
}
