//! The actions gestures are made for on macOS, in the Linux app's categories, and finding the ones
//! to offer, as `src/bin/gestos/suggestions.rs` and `actions.rs` do on Linux. Actions keep their
//! Linux names where they do the same thing; only what's the Mac's own is named as macOS names
//! it. They're saved as the same actions as on Linux, so a gestures file works on both.

use crate::config::{ActionType, Gesture};
use crate::key_steps::KeyStep;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::RwLock;

/// The groups actions are offered in, in the Linux app's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, serde::Deserialize)]
pub enum Category {
    // First, as using apps is what gestures are most for: opening them, then what's done inside
    // them.
    Apps,
    Folders,
    Wheels,
    InsideApps,
    KeyboardShortcuts,
    Windows,
    Navigation,
    Screenshots,
    SoundAndMedia,
    Launchers,
    System,
    Accessibility,
    Advanced,
    Other,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Category::Apps => "Open App",
            Category::Folders => "Open Folder",
            Category::Wheels => "Open Action Wheel",
            Category::InsideApps => "Actions inside Apps",
            Category::KeyboardShortcuts => "Keyboard Shortcuts",
            Category::Windows => "Windows",
            Category::Navigation => "Navigation",
            Category::Screenshots => "Screenshots",
            Category::SoundAndMedia => "Sound and Media",
            Category::Launchers => "Launchers",
            Category::System => "System",
            Category::Accessibility => "Accessibility",
            Category::Advanced => "Advanced",
            Category::Other => "Other",
        }
    }

    /// Its SF Symbol, in place of the Linux app's icon.
    pub fn symbol(self) -> &'static str {
        match self {
            Category::Apps => "square.grid.3x3",
            Category::Folders => "folder",
            Category::Wheels => "circle.circle",
            Category::InsideApps => "macwindow.on.rectangle",
            Category::KeyboardShortcuts => "keyboard",
            Category::Windows => "macwindow",
            Category::Navigation => "rectangle.3.group",
            Category::Screenshots => "camera",
            Category::SoundAndMedia => "speaker.wave.2",
            Category::Launchers => "arrow.up.forward.app",
            Category::System => "gearshape",
            Category::Accessibility => "accessibility",
            Category::Advanced => "terminal",
            Category::Other => "ellipsis.circle",
        }
    }
}

/// An action to make a gesture for, as the Linux app's `EditorActionOption`.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionOption {
    pub action: ActionType,
    pub name: String,
    pub category: Category,
}

impl ActionOption {
    /// How the window names it: the action as saved, which is never the same for two options.
    pub fn key(&self) -> String {
        self.action.to_string().trim().to_string()
    }
}

/// The standard shortcuts apps share, from Apple's Human Interface Guidelines, as the Linux app
/// takes GNOME's: https://developer.apple.com/design/human-interface-guidelines/keyboards
/// After them, ones for going around that the guidelines don't list, as the Linux app has GNOME's,
/// from Apple's support pages. Zoom Out's ⌘− is Smaller, so it isn't listed twice.
/// Each is named as macOS menus name it, and shown with its keys, as "Copy (⌘C)". Left out are
/// the system's own, which aren't app actions: Spotlight, switching apps, moving focus, screen
/// zoom and contrast, screenshots, Look Up, which is an action of its own, logging out, input
/// sources, and moving the selection with the arrow keys. So is Get Info, whose ⌘I is also
/// Italic, as the Linux app leaves out Duplicate. So are those only some apps have, like Show Fonts,
/// Show Toolbar, Copy Style or Check Document Now: they're on those apps' pages, from their menus.
const STANDARD_SHORTCUTS: &[(&str, &str)] = &[
    // The app and its windows
    ("Settings", "Super+comma"),
    ("Help", "Shift+Super+slash"),
    ("Hide", "Super+H"),
    ("Hide Others", "Alt+Super+H"),
    ("Quit", "Super+Q"),
    ("Close", "Super+W"),
    ("Close File", "Shift+Super+W"),
    ("Close All", "Alt+Super+W"),
    ("Minimize", "Super+M"),
    ("Minimize All", "Alt+Super+M"),
    ("Next Window", "Super+grave"),
    ("Previous Window", "Shift+Super+grave"),
    ("Enter Full Screen", "Control+Super+F"),
    ("Cancel", "Super+period"),
    // Documents
    ("New", "Super+N"),
    ("Open", "Super+O"),
    ("Save", "Super+S"),
    ("Duplicate", "Shift+Super+S"),
    ("Print", "Super+P"),
    ("Page Setup", "Shift+Super+P"),
    // Editing
    ("Undo", "Super+Z"),
    ("Redo", "Shift+Super+Z"),
    ("Cut", "Super+X"),
    ("Copy", "Super+C"),
    ("Paste", "Super+V"),
    ("Paste As", "Shift+Super+V"),
    ("Select All", "Super+A"),
    ("Deselect All", "Shift+Super+A"),
    ("Emoji & Symbols", "Control+Super+space"),
    // Finding
    ("Find", "Super+F"),
    ("Find Next", "Super+G"),
    ("Find Previous", "Shift+Super+G"),
    ("Jump to Selection", "Super+J"),
    ("Jump to Search Field", "Alt+Super+F"),
    // Formatting
    ("Bold", "Super+B"),
    ("Italic", "Super+I"),
    ("Underline", "Super+U"),
    ("Bigger", "Shift+Super+equal"),
    ("Smaller", "Super+minus"),
    ("Align Left", "Shift+Super+bracketleft"),
    ("Center", "Shift+Super+backslash"),
    ("Align Right", "Shift+Super+bracketright"),
    // Going around, as Apple's "Mac keyboard shortcuts" has them for Finder and documents:
    // https://support.apple.com/en-us/102650
    ("Back", "Super+bracketleft"),
    ("Forward", "Super+bracketright"),
    ("Enclosing Folder", "Super+Up"),
    ("Home", "Shift+Super+H"),
    ("Reload Page", "Super+R"),
    ("Page Up", "Page_Up"),
    ("Page Down", "Page_Down"),
    ("Scroll to Beginning", "Home"),
    ("Scroll to End", "End"),
    // And as Safari's help has them:
    // https://support.apple.com/guide/safari/keyboard-and-other-shortcuts-cpsh003/mac
    ("Open Location", "Super+L"),
    ("Zoom In", "Super+equal"),
];

/// The SF Symbol of each standard shortcut, by its name, as macOS's menus and toolbars show those
/// actions.
const SHORTCUT_SYMBOLS: &[(&str, &str)] = &[
    ("Settings", "gearshape"),
    ("Help", "questionmark.circle"),
    ("Hide", "eye.slash"),
    ("Hide Others", "eye.slash.circle"),
    ("Quit", "power"),
    ("Close", "xmark.square"),
    ("Close File", "xmark.square"),
    ("Close All", "xmark.rectangle"),
    ("Minimize", "minus.square"),
    ("Minimize All", "rectangle.stack.badge.minus"),
    ("Next Window", "macwindow.on.rectangle"),
    ("Previous Window", "macwindow.on.rectangle"),
    ("Enter Full Screen", "arrow.up.left.and.arrow.down.right"),
    ("Cancel", "xmark.circle"),
    ("New", "doc.badge.plus"),
    ("Open", "folder"),
    ("Save", "square.and.arrow.down"),
    ("Duplicate", "plus.square.on.square"),
    ("Print", "printer"),
    ("Page Setup", "doc.text"),
    ("Undo", "arrow.uturn.backward"),
    ("Redo", "arrow.uturn.forward"),
    ("Cut", "scissors"),
    ("Copy", "doc.on.doc"),
    ("Paste", "doc.on.clipboard"),
    ("Paste As", "list.clipboard"),
    ("Select All", "checkmark.square"),
    ("Deselect All", "square"),
    ("Emoji & Symbols", "face.smiling"),
    ("Find", "magnifyingglass"),
    ("Find Next", "arrow.down.circle"),
    ("Find Previous", "arrow.up.circle"),
    ("Jump to Selection", "scope"),
    ("Jump to Search Field", "magnifyingglass.circle"),
    ("Bold", "bold"),
    ("Italic", "italic"),
    ("Underline", "underline"),
    ("Bigger", "textformat.size.larger"),
    ("Smaller", "textformat.size.smaller"),
    ("Align Left", "text.alignleft"),
    ("Center", "text.aligncenter"),
    ("Align Right", "text.alignright"),
    ("Back", "chevron.backward"),
    ("Forward", "chevron.forward"),
    ("Enclosing Folder", "arrow.turn.left.up"),
    ("Home", "house"),
    ("Reload Page", "arrow.clockwise"),
    ("Page Up", "chevron.up"),
    ("Page Down", "chevron.down"),
    ("Scroll to Beginning", "arrow.up.to.line"),
    ("Scroll to End", "arrow.down.to.line"),
    ("Open Location", "link"),
    ("Zoom In", "plus.magnifyingglass"),
];

/// The symbol of a standard shortcut, by its keys, as it's a standard action.
pub fn shortcut_symbol(keys: &str) -> Option<&'static str> {
    let (name, _) = STANDARD_SHORTCUTS.iter().find(|(_, shortcut)| same_keys(shortcut, keys))?;
    SHORTCUT_SYMBOLS.iter().find(|(own, _)| own == name).map(|(_, symbol)| *symbol)
}

/// The symbol an action is shown with: a standard shortcut's own, a window action's, showing
/// where it puts the window, or its category's.
pub fn action_symbol(action: &ActionType, category: Category) -> &'static str {
    match action {
        ActionType::Keypress(keys) => shortcut_symbol(keys).unwrap_or(category.symbol()),
        ActionType::Mac(key) => crate::mac_actions::symbol(key).unwrap_or(category.symbol()),
        ActionType::Kill => "xmark.square",
        ActionType::ToggleMaximized | ActionType::Maximize => crate::mac_actions::fill_symbol(),
        ActionType::Iconify => "minus.square",
        ActionType::Raise => "macwindow.on.rectangle",
        ActionType::ToggleFullscreen => "arrow.up.left.and.arrow.down.right",
        ActionType::ToggleTileWindows => "square.grid.2x2",
        _ => category.symbol(),
    }
}

/// A shortcut's name with its keys as macOS writes them: "Copy (⌘C)".
pub fn labelled_shortcut_name(name: &str, keys: &str) -> String {
    format!("{name} ({})", crate::keycodes::label(keys).unwrap_or_else(|| keys.to_string()))
}

/// Whether two shortcuts are the same keys, written in any order or case.
pub fn same_keys(a: &str, b: &str) -> bool {
    let parts = |keys: &str| -> BTreeSet<String> {
        keys.split('+').map(|key| key.trim().to_lowercase()).filter(|key| !key.is_empty()).collect()
    };
    parts(a) == parts(b)
}

pub fn standard_shortcut_name(keys: &str) -> Option<String> {
    STANDARD_SHORTCUTS
        .iter()
        .find(|(_, shortcut)| same_keys(shortcut, keys))
        .map(|(name, shortcut)| labelled_shortcut_name(name, shortcut))
}

/// The installed apps, by bundle ID and name, as the window finds them.
static APPS: RwLock<Vec<(String, String)>> = RwLock::new(Vec::new());

pub fn set_apps(apps: Vec<(String, String)>) {
    if let Ok(mut known) = APPS.write() {
        *known = apps;
    }
}

/// The installed apps, by bundle ID and name, sorted by name: those gestures can be made inside.
pub fn installed_apps() -> Vec<(String, String)> {
    let mut apps = APPS.read().map(|apps| apps.clone()).unwrap_or_default();
    apps.sort_by_cached_key(|(_, name)| name.to_lowercase());
    apps
}

pub fn app_name(id: &str) -> String {
    APPS.read()
        .ok()
        .and_then(|apps| apps.iter().find(|(app, _)| app == id).map(|(_, name)| name.clone()))
        .unwrap_or_else(|| id.to_string())
}

/// The app an action opens, when that's all it does: the action each app has, as on Linux.
pub fn opened_app(action: &ActionType) -> Option<&str> {
    match action {
        ActionType::Keyboard(steps) => match steps.as_slice() {
            [KeyStep::Open(app)] => Some(app.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// The app a gesture opens first, as one opening an app and then pressing keys in it does.
pub fn first_app(action: &ActionType) -> Option<&str> {
    match action {
        ActionType::Keyboard(steps) => match steps.first() {
            Some(KeyStep::Open(app)) => Some(app.as_str()),
            _ => None,
        },
        _ => None,
    }
}

fn option(action: ActionType, name: &str, category: Category) -> ActionOption {
    ActionOption { action, name: name.to_string(), category }
}

/// Every action offered, in the Linux app's order: the standard shortcuts, the ones made one's
/// own, the Mac's actions, then one to open each app.
pub fn options() -> Vec<ActionOption> {
    use ActionType::*;
    use Category::*;
    let mut options: Vec<ActionOption> = STANDARD_SHORTCUTS
        .iter()
        .map(|(name, keys)| option(Keypress(keys.to_string()), &labelled_shortcut_name(name, keys), KeyboardShortcuts))
        .collect();
    options.extend([
        option(Keypress(String::new()), "Custom Keyboard Shortcut", KeyboardShortcuts),
        option(Keyboard(Vec::new()), "Advanced Action", Advanced),
        option(Kill, "Close Window", Windows),
        option(ToggleMaximized, "Fill", Windows),
        option(Iconify, "Minimize", Windows),
        option(Raise, "Raise Window", Windows),
        option(ToggleFullscreen, "Full Screen", Windows),
        option(ToggleTileWindows, "Toggle Tile Windows", Windows),
        option(WorkspaceLeft, "Workspace Left", Navigation),
        option(WorkspaceRight, "Workspace Right", Navigation),
        option(ShowOverview, "Mission Control", Navigation),
        option(WorkspaceDown, "App Exposé", Navigation),
        option(ShowDesktop, "Show Desktop", Navigation),
        option(ShowAppGrid, "Launchpad", Navigation),
        option(Screenshot, "Take Screenshot", Screenshots),
        option(ScreenshotWindow, "Screenshot Window", Screenshots),
        option(ScreenshotArea, "Screenshot Area", Screenshots),
        option(VolumeUp, "Volume Up", SoundAndMedia),
        option(VolumeDown, "Volume Down", SoundAndMedia),
        option(VolumeMute, "Volume Mute", SoundAndMedia),
        option(WheelSlider(crate::slider::SliderTarget::Volume), "Wheel Adjusts Volume", SoundAndMedia),
        option(WheelSlider(crate::slider::SliderTarget::Brightness), "Wheel Adjusts Brightness", SoundAndMedia),
        option(MediaPlay, "Play/Pause Media", SoundAndMedia),
        option(MediaNext, "Next Track", SoundAndMedia),
        option(MediaPrev, "Previous Track", SoundAndMedia),
        option(Terminal, "Open Terminal", Launchers),
        option(Www, "Web Browser", Launchers),
        option(Home, "Open Home Folder", Folders),
        option(Email, "Email Client", Launchers),
        option(Search, "System Search", Launchers),
        option(Calculator, "Calculator", Launchers),
        option(ControlCenter, "System Settings", Launchers),
        option(Lookup, "Look Up Selection", Launchers),
        option(LockScreen, "Lock Screen", System),
        option(Logout, "Log Out", System),
        option(Keypress("Super+F5".to_string()), &labelled_shortcut_name("VoiceOver", "Super+F5"), Accessibility),
        option(Keypress("Alt+Super+8".to_string()), &labelled_shortcut_name("Zoom", "Alt+Super+8"), Accessibility),
        // Under System, as Typing would have it alone.
        option(Keypress("Control+space".to_string()), &labelled_shortcut_name("Next Input Source", "Control+space"), System),
        option(Execute(Default::default()), "Run Command in Shell", Advanced),
        option(Abort, "Abort Gesture", Other),
    ]);
    // macOS's own actions, as GNOME's are offered on Linux.
    for (key, category) in crate::mac_actions::OFFERED.iter().filter(|(key, _)| crate::mac_actions::available(key)) {
        let name = crate::config::mac_action_name(key).unwrap_or(key);
        options.push(option(Mac(key.to_string()), name, *category));
    }
    // The action templates that come with Gestos and the user's own, under Advanced, as on Linux.
    // Those for some apps are on those apps' pages instead.
    for template in crate::action_templates::load().into_iter().filter(|template| template.apps.is_empty()) {
        options.push(option(Template(template.id.clone()), &template.name, Advanced));
    }
    // Finder's standard folders, as Linux offers the folders bookmarked in Files.
    let home = std::env::var("HOME").unwrap_or_default();
    for folder in crate::folders::mac_standard_folders(&home) {
        options.push(option(OpenFolder(folder.location), &format!("Open {}", folder.name), Folders));
    }
    // Any other folder, chosen before the gesture is drawn.
    options.push(option(OpenFolder(String::new()), "Other Folder", Folders));
    // Each action wheel, Gestos's and the user's, as on Linux.
    for wheel in crate::action_wheels::current().wheels() {
        options.push(option(OpenActionWheel(wheel.id), &crate::action_wheels::wheel_title(&wheel.name), Wheels));
    }
    if let Ok(apps) = APPS.read() {
        for (id, name) in apps.iter() {
            options.push(option(Keyboard(vec![KeyStep::Open(id.clone())]), &format!("Open {name}"), Apps));
        }
    }
    options
}

/// Whether a gesture's action is the one an option offers, as the Linux app's `action_matches`.
/// A shortcut that isn't a standard one is the Custom Keyboard Shortcut's, a command is Run
/// Command's, and steps that do more than open an app are an Advanced Action's.
pub fn action_matches(action: &ActionType, option: &ActionOption) -> bool {
    match (action, &option.action) {
        (ActionType::Keypress(keys), ActionType::Keypress(offered)) => {
            same_keys(keys, offered) || (offered.is_empty() && standard_shortcut_name(keys).is_none())
        }
        (ActionType::Keyboard(_), ActionType::Keyboard(steps)) if steps.is_empty() => opened_app(action).is_none(),
        (ActionType::Keyboard(steps), ActionType::Keyboard(offered)) => steps == offered,
        (ActionType::Execute(_), ActionType::Execute(offered)) => offered.text.is_empty(),
        (ActionType::Maximize | ActionType::Restore, ActionType::ToggleMaximized) => true,
        (ActionType::WorkspaceUp, ActionType::ShowOverview) => true,
        (a, b) => a == b,
    }
}

/// What an action does, so that different entries for one action count as the same. Actions
/// completed by a value have none, as any number of gestures can use them.
fn action_identity(action: &ActionType) -> Option<String> {
    match action {
        ActionType::Keypress(keys) if keys.is_empty() => None,
        ActionType::Keypress(keys) => {
            let mut parts: Vec<String> = keys.split('+').map(|k| k.trim().to_lowercase()).collect();
            parts.sort();
            Some(format!("keypress:{}", parts.join("+")))
        }
        ActionType::Keyboard(steps) if steps.is_empty() => None,
        ActionType::Keyboard(steps) => Some(format!("keyboard:{}", crate::key_steps::format_steps(steps))),
        ActionType::Click(_) => None,
        ActionType::Execute(command) if command.text.is_empty() => None,
        ActionType::Execute(command) => Some(format!("execute:{}", command.text)),
        ActionType::OpenFolder(location) if location.is_empty() => None,
        ActionType::Maximize | ActionType::Restore => Some(ActionType::ToggleMaximized.to_string()),
        ActionType::WorkspaceUp => Some(ActionType::ShowOverview.to_string()),
        other => Some(other.to_string()),
    }
}

/// Whether two actions are the same one, as an action has one gesture. A generic one, with nothing
/// set yet, is none.
pub fn same_action(a: &ActionType, b: &ActionType) -> bool {
    action_identity(a).is_some_and(|identity| action_identity(b) == Some(identity))
}

/// Whether an action is an option's own: the same one, and not one only made with it, as a
/// command is with Run Command in Shell.
pub fn is_action_of(action: &ActionType, option: &ActionOption) -> bool {
    same_action(action, &option.action)
}

fn is_in_use(option: &ActionOption, gestures: &[Gesture]) -> bool {
    let Some(identity) = action_identity(&option.action) else { return false };
    gestures
        .iter()
        .filter(|g| !g.is_deleted)
        .flat_map(|g| &g.actions)
        .any(|action| action_identity(action).as_ref() == Some(&identity))
}

/// Whether a search matches some text, ignoring case. A space works like `.*`: the words must
/// appear in that order, with anything between them.
pub fn search_matches(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    let query = query.to_lowercase();
    let mut remaining = text.as_str();
    for word in query.split_whitespace() {
        match remaining.find(word) {
            Some(position) => remaining = &remaining[position + word.len()..],
            None => return false,
        }
    }
    true
}

fn text_rank(text: &str, query: &str) -> Option<u8> {
    if !search_matches(text, query) {
        return None;
    }
    let text = text.to_lowercase();
    let first_word = query.split_whitespace().next().unwrap_or(query);
    if text == query {
        Some(0)
    } else if text.starts_with(first_word) {
        Some(1)
    } else if text.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(first_word)) {
        Some(2)
    } else {
        Some(3)
    }
}

/// The ones made one's own: they can do what any other does, so they're always offered.
pub fn is_open_ended(option: &ActionOption) -> bool {
    match &option.action {
        ActionType::Execute(command) => command.text.is_empty(),
        ActionType::Keyboard(steps) => steps.is_empty(),
        ActionType::Keypress(keys) => keys.is_empty(),
        _ => false,
    }
}

const NOT_FOUND: u8 = u8::MAX;

fn is_listed(option: &ActionOption) -> bool {
    !matches!(option.action, ActionType::Abort)
}

/// Actions matching the search that no gesture uses yet, best first. With nothing to search for,
/// every action no gesture uses yet.
pub fn find_suggestions(options: &[ActionOption], gestures: &[Gesture], query: &str) -> Vec<ActionOption> {
    let query = query.trim().to_lowercase();
    let mut matches: Vec<(u8, &ActionOption)> = options
        .iter()
        .filter(|option| is_listed(option) && !is_in_use(option, gestures))
        .filter_map(|option| {
            if query.is_empty() {
                Some((0, option))
            } else {
                text_rank(&option.name, &query)
                    .or_else(|| is_open_ended(option).then_some(NOT_FOUND))
                    .map(|rank| (rank, option))
            }
        })
        .collect();
    let mut best_ranks: HashMap<String, u8> = HashMap::new();
    for (rank, option) in &matches {
        if let Some(identity) = action_identity(&option.action) {
            let best = best_ranks.entry(identity).or_insert(*rank);
            *best = (*best).min(*rank);
        }
    }
    matches.sort_by_cached_key(|(rank, option)| {
        let shared_rank = action_identity(&option.action)
            .and_then(|identity| best_ranks.get(&identity).copied())
            .unwrap_or(*rank);
        // Keyboard shortcuts stay together after the other actions, with the generic one first.
        let opens_app = opened_app(&option.action).is_some();
        let (is_shortcut, is_named_shortcut) = match &option.action {
            ActionType::Keypress(keys) => (true, !keys.is_empty()),
            _ if opens_app => (false, false),
            ActionType::Keyboard(steps) => (true, !steps.is_empty()),
            _ => (false, false),
        };
        // Gestos's own actions first, then one to open each app, as there are many of those.
        let group = if opens_app { 2 } else { 0 };
        let is_advanced = matches!(&option.action, ActionType::Keyboard(steps) if steps.is_empty());
        (*rank == NOT_FOUND, is_shortcut, shared_rank, group, is_named_shortcut, is_advanced, option.name.to_lowercase())
    });
    let mut seen = HashSet::new();
    matches
        .into_iter()
        .filter(|(_, option)| match action_identity(&option.action) {
            Some(identity) => seen.insert(identity),
            None => true,
        })
        .map(|(_, option)| option.clone())
        .collect()
}

/// An entry in the list of what to create a gesture for.
#[derive(Debug, Clone)]
pub enum Suggestion {
    Action(ActionOption),
    Category(Category, usize),
    /// An app's page, of what's done inside it, by its bundle ID.
    App(String),
}

pub fn is_build_your_own(option: &ActionOption) -> bool {
    match &option.action {
        ActionType::Keyboard(steps) => steps.is_empty(),
        ActionType::Execute(command) => command.text.is_empty(),
        ActionType::OpenFolder(location) => location.is_empty(),
        _ => false,
    }
}

pub fn is_custom_shortcut(option: &ActionOption) -> bool {
    matches!(&option.action, ActionType::Keypress(keys) if keys.is_empty())
}

pub fn is_advanced(option: &ActionOption) -> bool {
    matches!(&option.action, ActionType::Keyboard(steps) if steps.is_empty())
}

/// How the actions found are offered: in their categories while nothing is searched for or picked
/// out, however few there are, and otherwise as they are. In a category, the ones made one's own come apart,
/// first.
pub fn arrange_suggestions(
    found: Vec<ActionOption>,
    searching: bool,
    open_category: Option<Category>,
    gestures_in: &BTreeMap<Category, usize>,
) -> (Vec<ActionOption>, Vec<Suggestion>) {
    if let Some(category) = open_category {
        let (apart, in_it): (Vec<_>, Vec<_>) = found
            .into_iter()
            .filter(|option| option.category == category)
            .partition(|option| is_custom_shortcut(option) || is_build_your_own(option));
        return (apart, in_it.into_iter().map(Suggestion::Action).collect());
    }
    if searching {
        return (Vec::new(), found.into_iter().map(Suggestion::Action).collect());
    }
    let mut categories: BTreeSet<Category> = found.iter().map(|option| option.category).collect();
    categories.extend(gestures_in.keys());
    // What's done inside apps is on each app's page, which this leads to, as long as there are apps.
    if categories.contains(&Category::Apps) {
        categories.insert(Category::InsideApps);
    }
    let categories = categories
        .into_iter()
        .map(|category| Suggestion::Category(category, gestures_in.get(&category).copied().unwrap_or(0)))
        .collect();
    (Vec::new(), categories)
}

/// The categories the Gestures window's sidebar lists, in their order, each with how many gestures
/// are in it: those with actions to offer or gestures in them, however few actions there are.
pub fn sidebar_categories(options: &[ActionOption], gestures: &[Gesture]) -> Vec<(Category, usize)> {
    let found = find_suggestions(options, gestures, "");
    let gestures_in = gestures_by_category(gestures, options);
    arrange_suggestions(found, false, None, &gestures_in)
        .1
        .into_iter()
        .filter_map(|suggestion| match suggestion {
            Suggestion::Category(category, count) => Some((category, count)),
            _ => None,
        })
        .collect()
}

/// The option a gesture's action is, if any is offered.
pub fn option_of(action: &ActionType, options: &[ActionOption]) -> Option<ActionOption> {
    options.iter().find(|option| action_matches(action, option)).cloned()
}

/// The category a gesture is in: the one its action is offered in. A gesture for some apps is
/// the apps', whatever it does, and is on their pages.
pub fn gesture_category(gesture: &Gesture, options: &[ActionOption]) -> Option<Category> {
    if !gesture.apps.is_empty() && !gesture.actions.is_empty() {
        return Some(Category::InsideApps);
    }
    action_category(gesture, options)
}

/// The category of what a gesture does, wherever it works.
pub fn action_category(gesture: &Gesture, options: &[ActionOption]) -> Option<Category> {
    let action = gesture.actions.first()?;
    Some(match option_of(action, options) {
        Some(option) => option.category,
        None => match action {
            ActionType::Execute(_) | ActionType::Keyboard(_) | ActionType::Template(_) => Category::Advanced,
            ActionType::Maximize | ActionType::Restore | ActionType::Lower => Category::Windows,
            ActionType::Home | ActionType::OpenFolder(_) => Category::Folders,
            _ => Category::Other,
        },
    })
}

pub fn gestures_by_category(gestures: &[Gesture], options: &[ActionOption]) -> BTreeMap<Category, usize> {
    let mut counts = BTreeMap::new();
    for gesture in gestures.iter().filter(|g| !g.is_deleted) {
        if let Some(category) = gesture_category(gesture, options) {
            *counts.entry(category).or_default() += 1;
        }
    }
    counts
}

/// Whether the Mac can do an action.
pub fn works_here(action: &ActionType) -> bool {
    match action {
        ActionType::Keypress(keys) => crate::keycodes::parse_combo(keys).is_ok(),
        ActionType::Lower
        | ActionType::Gnome(_)
        | ActionType::Kde(_, _)
        | ActionType::ToggleMiddleButtonWindows
        | ActionType::ToggleMiddleClickPaste => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mac_template_can_be_read() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("action-templates");
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            let template = crate::action_templates::from_text(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            // Its commands quote what they're given, as Gestos warns otherwise.
            for step in &template.steps {
                if let crate::key_steps::KeyStep::Run(command) = step {
                    assert_eq!(crate::action_templates::unquoted_variable(&command.text), None, "{}", template.id);
                }
            }
            // Those for files are Finder's, as Linux's are the file manager's.
            assert!(template.apps.is_empty() || template.apps == ["com.apple.finder"], "{}", template.id);
            count += 1;
        }
        assert!(count >= 10);
    }

    fn gesture(action: ActionType) -> Gesture {
        Gesture {
            id: "a".into(),
            name: "A".into(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: vec![action],
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Default::default(),
            apps: Vec::new(),
        }
    }

    #[test]
    fn folders_are_opened_from_their_own_category() {
        let options = options();
        let home = options.iter().find(|option| option.action == ActionType::Home).unwrap();
        assert_eq!((home.name.as_str(), home.category), ("Open Home Folder", Category::Folders));
        for option in options.iter().filter(|option| matches!(&option.action, ActionType::OpenFolder(l) if !l.is_empty())) {
            assert_eq!(option.category, Category::Folders);
            assert!(option.name.starts_with("Open "));
        }
        let gone = Gesture {
            id: "gone".into(),
            name: "Open folder".into(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: vec![ActionType::OpenFolder("/no/such/folder".into())],
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Default::default(),
            apps: Vec::new(),
        };
        assert_eq!(action_category(&gone, &options), Some(Category::Folders));
    }

    #[test]
    fn every_standard_shortcut_has_a_symbol() {
        for (name, keys) in STANDARD_SHORTCUTS {
            assert!(shortcut_symbol(keys).is_some(), "{name}");
        }
        for (name, _) in SHORTCUT_SYMBOLS {
            assert!(STANDARD_SHORTCUTS.iter().any(|(own, _)| own == name), "{name}");
        }
    }

    #[test]
    fn every_standard_shortcut_is_keys_gestos_can_press() {
        for (name, keys) in STANDARD_SHORTCUTS {
            assert!(crate::keycodes::parse_combo(keys).is_ok(), "{name}: {keys}");
        }
        // Two presets with the same keys would be one action shown twice.
        for (i, (_, keys)) in STANDARD_SHORTCUTS.iter().enumerate() {
            assert!(!STANDARD_SHORTCUTS[i + 1..].iter().any(|(_, other)| same_keys(keys, other)), "{keys}");
        }
    }

    #[test]
    fn every_option_is_an_action_gestos_reads_back() {
        for option in options() {
            let read = ActionType::from_string(&option.key());
            assert_eq!(read.as_ref(), Some(&option.action), "{}", option.key());
        }
    }

    #[test]
    fn searching_puts_the_open_ended_actions_last() {
        let found = find_suggestions(&options(), &[], "hide others");
        assert_eq!(found[0].name, "Hide Others (⌥⌘H)");
        let last: Vec<&str> = found.iter().rev().take(3).map(|o| o.name.as_str()).collect();
        assert!(last.contains(&"Run Command in Shell"));
        assert!(last.contains(&"Advanced Action"));
    }

    #[test]
    fn actions_in_use_are_not_offered_again() {
        let used = [gesture(ActionType::WorkspaceRight)];
        assert!(!find_suggestions(&options(), &used, "").iter().any(|o| o.action == ActionType::WorkspaceRight));
        // Those completed by a value are, as any number of gestures can use them.
        let shortcut = [gesture(ActionType::Keypress("Super+K".into()))];
        assert!(find_suggestions(&options(), &shortcut, "").iter().any(is_custom_shortcut));
    }

    #[test]
    fn many_actions_are_offered_by_category() {
        let found = find_suggestions(&options(), &[], "");
        let (apart, shown) = arrange_suggestions(found.clone(), false, None, &BTreeMap::new());
        assert!(apart.is_empty() && shown.iter().all(|s| matches!(s, Suggestion::Category(_, _))));
        let (apart, _) = arrange_suggestions(found, false, Some(Category::KeyboardShortcuts), &BTreeMap::new());
        assert_eq!(apart.len(), 1);
        assert!(is_custom_shortcut(&apart[0]));
    }

    #[test]
    fn gestures_are_in_their_actions_categories() {
        let options = options();
        assert_eq!(gesture_category(&gesture(ActionType::Kill), &options), Some(Category::Windows));
        assert_eq!(gesture_category(&gesture(ActionType::Keypress("Super+C".into())), &options), Some(Category::KeyboardShortcuts));
        assert_eq!(gesture_category(&gesture(ActionType::Execute(Default::default())), &options), Some(Category::Advanced));
        let mut for_app = gesture(ActionType::Kill);
        for_app.apps = vec!["com.apple.Safari".into()];
        assert_eq!(gesture_category(&for_app, &options), Some(Category::InsideApps));
    }

    #[test]
    fn a_shortcut_that_isnt_standard_is_the_custom_one() {
        let options = options();
        let custom = option_of(&ActionType::Keypress("Super+K".into()), &options).unwrap();
        assert!(is_custom_shortcut(&custom));
        let copy = option_of(&ActionType::Keypress("Super+C".into()), &options).unwrap();
        assert_eq!(copy.name, "Copy (⌘C)");
    }

    #[test]
    fn searches_match_words_in_order() {
        assert!(search_matches("Workspace Left", "work left"));
        assert!(!search_matches("Workspace Left", "left work"));
    }
}
