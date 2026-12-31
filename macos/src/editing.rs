//! The Gestures window's pages, and saving, deleting and restoring gestures, as the Linux app's
//! `main_window.rs` and `editor.rs` do, in `gestos.yaml`.

use crate::catalog::{self, ActionOption, Category, Suggestion};
use crate::config::{ActionType, Configuration, Gesture, OwnAction};
use crate::key_steps::{format_steps, parse_steps, KeyStep};
use crate::modifiers::Modifiers;
use crate::protractor::{confused_with, match_gesture, simplify_points, Point2D};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// Drawn points closer than this to the line between their neighbours are left out of what's
/// saved, which matches the same way, as gestures are compared by their shape.
const SIMPLIFY_EPSILON: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Held {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
}

impl From<Modifiers> for Held {
    fn from(m: Modifiers) -> Self {
        Held { control: m.ctrl, option: m.alt, shift: m.shift, command: m.super_key }
    }
}

impl From<Held> for Modifiers {
    fn from(h: Held) -> Self {
        Modifiers { ctrl: h.control, alt: h.option, shift: h.shift, super_key: h.command }
    }
}

pub(crate) fn load() -> Result<Configuration, String> {
    crate::gestures::make_file_if_missing();
    Configuration::load_trusted(crate::gestures::path())
}

/// An action as a row shows it.
#[derive(Debug, Clone, Serialize)]
pub struct OptionShown {
    /// The option, as `catalog::ActionOption::key`.
    pub key: String,
    pub name: String,
    pub symbol: &'static str,
    /// For an app's row, the app, whose icon it shows and whose page it opens.
    pub app: Option<String>,
    /// How many gestures there are for the app, or in the category.
    pub count: usize,
    /// For an app's row, whether gestures are disabled in it, which matters more than how many
    /// it has.
    pub paused: bool,
    /// A category's row opens its page rather than making a gesture.
    pub category: Option<Category>,
    /// Whether it opens a page, a category's or an app's, rather than the editor.
    pub opens_page: bool,
    /// Whether it makes something new, like a command, a custom shortcut or a wheel, rather than
    /// offering an action as it is. Its row ends in a plus instead of a chevron.
    pub creates_new: bool,
    /// The apps a gesture made from it starts in, as on an app's page.
    pub apps: Vec<String>,
    /// For one of an app's shortcuts, its keys, which a gesture made from it presses, and for an
    /// action the user made, its keys, command or steps.
    pub detail: Option<String>,
    /// For an action wheel's row, the wheel, which its details change.
    pub wheel: Option<String>,
    /// For an action template's row, its ID, whose steps its details customize.
    pub template: Option<String>,
    /// Whether the command in `detail` is given what's copied or selected.
    pub variables: bool,
    /// For an action the user made that has no gesture yet, the action, which its details
    /// change or delete, and what selects its row.
    pub own: Option<OwnAction>,
    pub own_row: Option<String>,
}

pub(crate) fn option_shown(option: &ActionOption, gestures: &[Gesture], query: &str) -> OptionShown {
    // An advanced action or a keyboard shortcut made from a search is named after it.
    let from_search = name_from_search(query, &option.name);
    let name = match (&from_search, catalog::is_advanced(option), catalog::is_custom_shortcut(option)) {
        (Some(name), true, _) => format!("Create Advanced Action: \u{201c}{name}\u{201d}"),
        (Some(name), _, true) => format!("Create Keyboard Shortcut: \u{201c}{name}\u{201d}"),
        _ => option.name.clone(),
    };
    let _ = gestures;
    let app = catalog::opened_app(&option.action).map(str::to_string);
    OptionShown {
        key: option.key(),
        name,
        symbol: catalog::action_symbol(&option.action, option.category),
        app,
        count: 0,
        paused: false,
        category: None,
        opens_page: false,
        creates_new: catalog::is_custom_shortcut(option) || catalog::is_build_your_own(option),
        apps: Vec::new(),
        detail: None,
        wheel: opened_wheel(&option.action),
        template: run_template(&option.action),
        variables: false,
        own: None,
        own_row: None,
    }
}

/// The action wheel an action opens, if it opens one.
fn opened_wheel(action: &ActionType) -> Option<String> {
    match action {
        ActionType::OpenActionWheel(id) => Some(id.clone()),
        _ => None,
    }
}

/// The action template an action runs, if it runs one that's there.
fn run_template(action: &ActionType) -> Option<String> {
    match action {
        ActionType::Template(id) if crate::action_templates::find(id).is_some() => Some(id.clone()),
        _ => None,
    }
}

fn category_shown(category: Category, count: usize) -> OptionShown {
    OptionShown {
        key: String::new(),
        name: category.name().to_string(),
        symbol: category.symbol(),
        app: None,
        count,
        paused: false,
        category: Some(category),
        opens_page: true,
        creates_new: false,
        apps: Vec::new(),
        detail: None,
        wheel: None,
        template: None,
        variables: false,
        own: None,
        own_row: None,
    }
}

/// An app, which opens its own page, of what's done inside it, with how many gestures are made
/// inside it, or that they're disabled there.
fn app_shown(app: &str, name: String, gestures: &[Gesture], paused: &[String]) -> OptionShown {
    OptionShown {
        key: String::new(),
        name,
        symbol: Category::InsideApps.symbol(),
        app: Some(app.to_string()),
        count: gestures_inside(gestures, app).count(),
        paused: paused.iter().any(|other| other == app),
        category: None,
        opens_page: true,
        creates_new: false,
        apps: Vec::new(),
        detail: None,
        wheel: None,
        template: None,
        variables: false,
        own: None,
        own_row: None,
    }
}

/// A gesture as a row and the editor show it.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub id: String,
    pub name: String,
    /// What its row calls it: its own name, if it was given one, or else what it does.
    pub title: String,
    pub points: Vec<[f64; 2]>,
    pub held: Held,
    pub apps: Vec<String>,
    /// What it does, under its name.
    pub description: String,
    /// Its keys, for a custom shortcut, which its row shows in place of its title.
    pub keys: Option<String>,
    pub symbol: &'static str,
    /// The app whose icon it shows: the one it opens, or the one shortcut it's for.
    pub app: Option<String>,
    pub works_here: bool,
    /// The option it edits as, and the value filled in for it.
    pub option: String,
    pub option_name: String,
    pub detail: String,
    pub variables: bool,
    /// Whether the user named it, rather than its action.
    pub named: bool,
    /// The action wheel it opens, which its details change.
    pub wheel: Option<String>,
    /// The action template it runs, whose steps its details customize.
    pub template: Option<String>,
    /// Whether it's a shortcut the user recorded, whose keys its details change.
    pub own_shortcut: bool,
}

/// The name a search gives a gesture made from it, unless it found the action by its own name.
pub fn name_from_search(query: &str, action_name: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() || catalog::search_matches(action_name, query) {
        return None;
    }
    let mut letters = query.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

/// What an action does, in words, as the Linux app's `get_action_human_readable`.
pub fn describe(action: &ActionType, options: &[ActionOption]) -> String {
    match action {
        ActionType::Keypress(keys) if keys.is_empty() => "Custom Keyboard Shortcut".to_string(),
        ActionType::Keypress(keys) => catalog::standard_shortcut_name(keys)
            .unwrap_or_else(|| catalog::labelled_shortcut_name("Custom Keyboard Shortcut", keys)),
        ActionType::Keyboard(steps) if steps.is_empty() => "Advanced Action".to_string(),
        ActionType::Keyboard(steps) => match catalog::opened_app(action) {
            Some(app) => format!("Open {}", catalog::app_name(app)),
            None => format!("Advanced Action ({})", crate::key_steps::describe_steps(steps)),
        },
        ActionType::Execute(command) => format!("Run {}", crate::config::short_command(&command.text)),
        _ => catalog::option_of(action, options).map(|o| o.name).unwrap_or_else(|| action.get_description()),
    }
}

/// The option a gesture edits as, with the value filled in for it, as the Linux app's
/// `option_for_gesture`. A shortcut named other than the standard one it presses stays custom.
fn editing_option(gesture: &Gesture, options: &[ActionOption]) -> (ActionOption, String, bool) {
    let action = gesture.actions.first().cloned().unwrap_or(ActionType::Abort);
    let custom = |is: fn(&ActionOption) -> bool| options.iter().find(|o| is(o)).cloned();
    let found = catalog::option_of(&action, options);
    let option = match (&found, &action) {
        (Some(option), ActionType::Keypress(_)) if !catalog::is_custom_shortcut(option) && option.name != gesture.name => {
            custom(catalog::is_custom_shortcut)
        }
        // One that opened an app no longer installed edits as an advanced action.
        (None, ActionType::Keyboard(_)) => custom(catalog::is_advanced),
        _ => found,
    }
    .unwrap_or_else(|| ActionOption { action: action.clone(), name: gesture.name.clone(), category: Category::Other });
    let (detail, variables) = match &action {
        ActionType::Keypress(keys) if catalog::is_custom_shortcut(&option) => (keys.clone(), false),
        ActionType::Keyboard(steps) if catalog::is_advanced(&option) => (format_steps(steps), false),
        ActionType::Execute(command) if catalog::is_open_ended(&option) => (command.text.clone(), command.variables),
        _ => (String::new(), false),
    };
    (option, detail, variables)
}

pub(crate) fn shown(gesture: &Gesture, options: &[ActionOption]) -> Shown {
    let action = gesture.actions.first().cloned().unwrap_or(ActionType::Abort);
    let (option, detail, variables) = editing_option(gesture, options);
    // As the Linux app's rows: a custom action or shortcut named by the user shows that name. A
    // custom shortcut that isn't shows its keys, and any other gesture what it does.
    let standard_name = match &action {
        ActionType::Keypress(keys) => catalog::standard_shortcut_name(keys),
        _ => None,
    };
    let named = matches!(action, ActionType::Keypress(_) | ActionType::Keyboard(_) | ActionType::Execute(_))
        && standard_name.as_deref() != Some(gesture.name.as_str())
        && !["Advanced Action", "Custom Action", "Keyboard Shortcut", "Custom Keyboard Shortcut", "Custom Keyboard Action", "Run Command"]
            .iter()
            .any(|prefix| gesture.name.starts_with(prefix));
    let keys = match &action {
        ActionType::Keypress(keys) if !named && standard_name.as_deref() != Some(gesture.name.as_str()) => {
            crate::keycodes::label(keys).or_else(|| Some(keys.clone()))
        }
        _ => None,
    };
    let title = match &action {
        _ if !named => describe(&action, options),
        ActionType::Keypress(keys) => with_keys(&gesture.name, keys),
        _ => gesture.name.clone(),
    };
    let app = catalog::first_app(&action).map(str::to_string).or_else(|| match (&action, gesture.apps.as_slice()) {
        (ActionType::Keypress(_), [app]) => Some(app.clone()),
        _ => None,
    });
    let category = catalog::gesture_category(gesture, options).unwrap_or(Category::Other);
    Shown {
        id: gesture.id.clone(),
        name: gesture.name.clone(),
        title,
        points: gesture.points.iter().map(|p| [p.x, p.y]).collect(),
        held: gesture.modifiers.into(),
        apps: gesture.apps.clone(),
        description: describe(&action, options),
        keys,
        // A shortcut named by the user is one of its own, whatever its keys.
        symbol: if named { category.symbol() } else { catalog::action_symbol(&action, category) },
        app,
        works_here: catalog::works_here(&action),
        option: option.key(),
        option_name: option.name,
        detail,
        variables,
        named,
        wheel: opened_wheel(&action),
        template: run_template(&action),
        own_shortcut: is_own_shortcut(gesture),
    }
}

/// A shortcut's name with its keys after it, as the standard shortcuts have them: "Jump (⇧⌘J)". One
/// that has them already, or that is only its keys, stays as it is.
fn with_keys(name: &str, keys: &str) -> String {
    let labelled = catalog::labelled_shortcut_name(name, keys);
    let label = &labelled[name.len()..];
    if name.ends_with(label) || label.trim().trim_matches(['(', ')']) == name { name.to_string() } else { labelled }
}

/// Whether a gesture presses a shortcut the user recorded, whose keys can be changed, rather than
/// one Gestos or an app's menus offer.
fn is_own_shortcut(gesture: &Gesture) -> bool {
    let Some(ActionType::Keypress(keys)) = gesture.actions.first() else { return false };
    let offered_by_app = || match gesture.apps.as_slice() {
        [app] => crate::menus::title_for(app, keys).is_some(),
        _ => false,
    };
    catalog::standard_shortcut_name(keys).as_deref() != Some(gesture.name.as_str()) && !offered_by_app()
}

/// Keys being recorded for a shortcut, and the gesture they're for, if it's made already.
#[derive(Debug, Deserialize)]
pub struct Recorded {
    pub keys: String,
    #[serde(default)]
    pub id: Option<String>,
}

/// What to say about keys that something else has already: another gesture, or a standard shortcut.
/// They can be used all the same.
pub fn shortcut_in_use(recorded: &Recorded) -> Result<Option<String>, String> {
    let config = load()?;
    let own = || {
        let pressed = ActionType::Keypress(recorded.keys.clone());
        let its = without_gesture(&config.own_actions, &config.gestures)
            .find(|own| action_of(own).is_some_and(|action| catalog::same_action(&action, &pressed)))?;
        Some(already_uses(if its.name.is_empty() { "Custom Keyboard Shortcut" } else { &its.name }))
    };
    Ok(in_use(&config.gestures, &recorded.keys, recorded.id.as_deref()).or_else(own))
}

fn in_use(gestures: &[Gesture], keys: &str, own_id: Option<&str>) -> Option<String> {
    let other = gestures.iter().find(|gesture| {
        !gesture.is_deleted
            && Some(gesture.id.as_str()) != own_id
            && matches!(gesture.actions.first(), Some(ActionType::Keypress(its)) if catalog::same_keys(its, keys))
    });
    other
        .map(|gesture| gesture.name.clone())
        .or_else(|| catalog::standard_shortcut_name(keys))
        .map(|name| already_uses(&name))
}

fn already_uses(name: &str) -> String {
    format!("\u{201c}{name}\u{201d} already uses this shortcut")
}

/// What an action the user made does, if it can be read.
fn action_of(own: &OwnAction) -> Option<ActionType> {
    ActionType::from_string(&own.action)
}

/// Whether a gesture runs an action the user made, in the same apps.
fn is_gesture_of(gesture: &Gesture, own: &OwnAction) -> bool {
    !gesture.is_deleted
        && is_for(own, &gesture.apps)
        && gesture.actions.first().zip(action_of(own)).is_some_and(|(its, action)| catalog::same_action(its, &action))
}

/// Whether an action the user made is for these apps, in any order.
fn is_for(own: &OwnAction, apps: &[String]) -> bool {
    own.apps.len() == apps.len() && own.apps.iter().all(|app| apps.contains(app))
}

/// The user's own actions that have no gesture, whose rows offer to set one. One with a gesture is
/// on its gesture's row, and is offered again if the gesture is deleted.
fn without_gesture<'a>(own: &'a [OwnAction], gestures: &'a [Gesture]) -> impl Iterator<Item = &'a OwnAction> {
    own.iter().filter(move |own| !gestures.iter().any(|g| is_gesture_of(g, own)))
}

/// What an action the user made was made with: "Custom Keyboard Shortcut", "Run Command in Shell"
/// or "Advanced Action".
fn made_with<'a>(own: &OwnAction, options: &'a [ActionOption]) -> Option<&'a ActionOption> {
    let action = action_of(own)?;
    options.iter().find(|option| match (&action, &option.action) {
        (ActionType::Keypress(_), ActionType::Keypress(keys)) => keys.is_empty(),
        (ActionType::Execute(_), ActionType::Execute(command)) => command.text.is_empty(),
        (ActionType::Keyboard(_), ActionType::Keyboard(steps)) => steps.is_empty(),
        _ => false,
    })
}

/// An action the user made, as a row that sets its gesture. It's called what its gesture's row
/// would be: a shortcut's keys are in place of a name, or after one.
fn own_shown(own: &OwnAction, options: &[ActionOption]) -> Option<OptionShown> {
    let (option, action) = (made_with(own, options)?, action_of(own)?);
    let (detail, variables) = match &action {
        ActionType::Keypress(keys) => (keys.clone(), false),
        ActionType::Keyboard(steps) => (format_steps(steps), false),
        ActionType::Execute(command) => (command.text.clone(), command.variables),
        _ => return None,
    };
    let in_menus = || match (&action, own.apps.as_slice()) {
        (ActionType::Keypress(keys), [app]) => crate::menus::title_for(app, keys),
        _ => None,
    };
    let name = Some(own.name.clone()).filter(|name| !name.is_empty()).or_else(in_menus);
    let name = match (name, &action) {
        (Some(name), ActionType::Keypress(keys)) => with_keys(&name, keys),
        (Some(name), _) => name,
        (None, ActionType::Keypress(keys)) => crate::keycodes::label(keys).unwrap_or_else(|| keys.clone()),
        (None, _) => describe(&action, options),
    };
    Some(OptionShown {
        name,
        apps: own.apps.clone(),
        detail: Some(detail),
        variables,
        creates_new: false,
        own: Some(own.clone()),
        own_row: Some(own_row(own)),
        ..option_shown(option, &[], "")
    })
}

fn own_row(own: &OwnAction) -> String {
    format!("own {} {}", own.apps.join(" "), own.action)
}

/// A change to the user's own actions: a new one, one changed, or without a new one, one deleted.
#[derive(Debug, Deserialize)]
pub struct OwnChange {
    #[serde(default)]
    pub old: Option<Edited>,
    #[serde(default)]
    pub new: Option<Edited>,
}

/// Where a change to the user's own actions shows: what selects its row, and its category.
#[derive(Debug, Default, Serialize)]
pub struct OwnSaved {
    pub row: String,
    pub category: Option<Category>,
    /// The action as its row now offers it, unless a gesture has it.
    pub option: Option<OptionShown>,
}

/// Saves a change to the user's own actions. One that has a gesture in the same apps already is on
/// that gesture's row, as an action has one gesture.
pub fn change_own(change: OwnChange) -> Result<OwnSaved, String> {
    let options = catalog::options();
    let new = change.new.as_ref().map(|edited| own_from(edited, &options)).transpose()?;
    let old = change.old.as_ref().map(|edited| own_from(edited, &options)).transpose()?;
    let mut config = load()?;
    let gesture = new.as_ref().and_then(|new| config.gestures.iter().find(|g| is_gesture_of(g, new)));
    let saved = match (gesture, &new) {
        (Some(gesture), _) => OwnSaved { row: gesture.name.clone(), category: catalog::gesture_category(gesture, &options), option: None },
        (None, Some(new)) => OwnSaved {
            row: own_row(new),
            category: made_with(new, &options).map(|option| option.category),
            option: own_shown(new, &options),
        },
        (None, None) => OwnSaved::default(),
    };
    replace_own(&mut config.own_actions, old.as_ref(), new);
    config.save_to_file().map_err(|e| format!("Couldn't save the action: {e}"))?;
    Ok(saved)
}

/// The action the user made, from what was filled in for it.
fn own_from(edited: &Edited, options: &[ActionOption]) -> Result<OwnAction, String> {
    if let Some(missing) = missing_in_action(edited) {
        return Err(missing.to_string());
    }
    let action = action_for(&find_option(&edited.option, options)?, &edited.detail, edited.variables)?;
    Ok(OwnAction { action: action.to_string(), name: edited.name.trim().to_string(), apps: edited.apps.clone() })
}

/// Puts an action in another's place, or last, and never the same one twice for the same apps.
fn replace_own(all: &mut Vec<OwnAction>, old: Option<&OwnAction>, new: Option<OwnAction>) {
    let same = |a: &OwnAction, b: &OwnAction| {
        let actions = action_of(a).zip(action_of(b));
        is_for(a, &b.apps) && (a.action == b.action || actions.is_some_and(|(a, b)| catalog::same_action(&a, &b)))
    };
    let mut place = all.len();
    if let Some(index) = old.and_then(|old| all.iter().position(|its| same(its, old))) {
        all.remove(index);
        place = index;
    }
    let Some(new) = new else { return };
    match all.iter_mut().find(|its| same(its, &new)) {
        Some(its) if !new.name.is_empty() => *its = new,
        Some(its) => its.action = new.action,
        None => all.insert(place, new),
    }
}

/// The gestures made inside an app, which work only there, and maybe in others too.
fn gestures_inside<'a>(gestures: &'a [Gesture], app: &'a str) -> impl Iterator<Item = &'a Gesture> {
    gestures.iter().filter(move |g| !g.is_deleted && g.apps.iter().any(|its| its == app))
}

/// The names of some apps, as a row says which it works in: "Safari", "Mail and Safari".
fn apps_named(apps: &[String]) -> String {
    let names: Vec<String> = apps.iter().map(|app| catalog::app_name(app)).collect();
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// Which page to show.
#[derive(Debug, Clone, Deserialize)]
pub struct PageRequest {
    #[serde(default)]
    pub category: Option<Category>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub query: String,
}

/// A row: a gesture, which is its action with its drawing at the end, or an action without one
/// yet, a category or an app.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Row {
    pub gesture: Option<Shown>,
    /// The apps a gesture works in, named after its title, on the main page.
    pub inside: Option<String>,
    pub option: Option<OptionShown>,
    /// The row that reads the app's menus again, on an app's page.
    pub reads_menus: bool,
}

impl Row {
    fn gesture(gesture: &Gesture, options: &[ActionOption], show_apps: bool) -> Row {
        let inside = (show_apps && !gesture.apps.is_empty()).then(|| apps_named(&gesture.apps));
        Row { gesture: Some(shown(gesture, options)), inside, ..Row::default() }
    }

    fn option(option: OptionShown) -> Row {
        Row { option: Some(option), ..Row::default() }
    }
}

/// A list of rows, under its heading. `apart` lists are the actions made one's own, set apart.
#[derive(Debug, Clone, Serialize)]
pub struct Section {
    pub heading: Option<String>,
    pub rows: Vec<Row>,
    pub apart: bool,
    /// A heading of the app's own, like a menu's title, smaller and dimmer than Gestos's.
    pub minor: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Page {
    pub title: Option<String>,
    pub symbol: Option<&'static str>,
    pub app: Option<String>,
    pub sections: Vec<Section>,
    /// What an empty page says: its title and description.
    pub empty: Option<(String, Option<String>)>,
    /// What a search that found no gestures says, above the actions it found.
    pub no_match: Option<String>,
    /// On an app's page, whether the shortcuts in its menus were ever read.
    pub menus_read: Option<bool>,
}

impl Page {
    fn add(&mut self, heading: Option<String>, rows: Vec<Row>, apart: bool) {
        if !rows.is_empty() {
            self.sections.push(Section { heading, rows, apart, minor: false });
        }
    }
}

fn suggestion_row(suggestion: &Suggestion, gestures: &[Gesture], query: &str, paused: &[String]) -> Row {
    Row::option(match suggestion {
        Suggestion::Action(option) => option_shown(option, gestures, query),
        Suggestion::Category(category, count) => category_shown(*category, *count),
        Suggestion::App(app) => app_shown(app, format!("Actions inside {}", catalog::app_name(app)), gestures, paused),
    })
}

/// Takes the gestures out of `left` that `is_its` says are an action's, in their order.
/// Rows in alphabetical order of what they show: a gesture's keys where its row shows them, or its
/// title, and an action's name. Rows that show the same keep their order.
fn sort_by_name(rows: &mut [Row]) {
    rows.sort_by_cached_key(|row| {
        let shown = match (&row.gesture, &row.option) {
            (Some(gesture), _) => gesture.keys.clone().unwrap_or_else(|| gesture.title.clone()),
            (None, Some(option)) => option.name.clone(),
            _ => String::new(),
        };
        shown.to_lowercase()
    });
}

fn take_gestures(left: &mut Vec<Gesture>, is_its: impl Fn(&Gesture) -> bool) -> Vec<Gesture> {
    let (taken, kept) = std::mem::take(left).into_iter().partition(|g| is_its(g));
    *left = kept;
    taken
}

/// Gestures by the category of what they do, in the categories' order, those that work only inside
/// some apps in theirs, or None when they're all in the same one, which needs no grouping.
fn by_category(gestures: &[Gesture], options: &[ActionOption]) -> Option<Vec<(Category, Vec<Gesture>)>> {
    let mut groups: Vec<(Category, Vec<Gesture>)> = Vec::new();
    for gesture in gestures {
        let category = if gesture.apps.is_empty() {
            catalog::action_category(gesture, options).unwrap_or(Category::Other)
        } else {
            Category::InsideApps
        };
        match groups.iter_mut().find(|(other, _)| *other == category) {
            Some((_, in_it)) => in_it.push(gesture.clone()),
            None => groups.push((category, vec![gesture.clone()])),
        }
    }
    if groups.len() < 2 {
        return None;
    }
    groups.sort_by_key(|(category, _)| *category);
    Some(groups)
}

/// A page of the Gestures window, as the Linux app's main, category and app pages.
pub fn page(request: &PageRequest) -> Result<Page, String> {
    let config = load()?;
    let gestures: Vec<Gesture> = config.gestures.iter().filter(|g| !g.is_deleted).cloned().collect();
    let options = catalog::options();
    if let Some(app) = &request.app {
        return Ok(searched(app_page(app, &gestures, &options, &config.own_actions), &request.query));
    }
    if let Some(category) = request.category {
        return Ok(searched(category_page(category, &gestures, &options, &config.gestures_paused, &config.own_actions), &request.query));
    }

    let query = request.query.trim();
    let searching = !query.is_empty();
    let visible: Vec<Gesture> = gestures
        .iter()
        .filter(|g| {
            catalog::search_matches(&g.name, query)
                || g.actions.first().is_some_and(|action| catalog::search_matches(&describe(action, &options), query))
        })
        .cloned()
        .collect();
    let mut page = Page { title: Some(GESTURES_PAGE_TITLE.to_string()), ..Page::default() };
    match by_category(&visible, &options) {
        Some(groups) => {
            for (category, in_it) in groups {
                let rows = in_it.iter().map(|g| Row::gesture(g, &options, true)).collect();
                page.add(Some(category.name().to_string()), rows, false);
            }
        }
        None => page.add(None, visible.iter().map(|g| Row::gesture(g, &options, true)).collect(), false),
    }
    // Without a search, the actions are in their categories, in the sidebar.
    if !searching {
        if visible.is_empty() {
            page.empty = Some((
                "No Gestures".to_string(),
                Some("Pick a category and give one of its actions a gesture.".to_string()),
            ));
        }
        return Ok(page);
    }

    let found = catalog::find_suggestions(&options, &gestures, query);
    let gestures_in = catalog::gestures_by_category(&gestures, &options);
    let (apart, mut found) = catalog::arrange_suggestions(found, searching, None, &gestures_in);
    // An app searched for by its name leads to what's done inside it, after opening it, if that's
    // still offered, or first.
    if searching {
        let first = query.to_lowercase();
        let first = first.split_whitespace().next().unwrap_or_default().to_string();
        let apps: Vec<String> = catalog::installed_apps()
            .into_iter()
            // By a word of its name starting with what's searched, so a letter or two don't bring
            // every app.
            .filter(|(_, name)| {
                let name = name.to_lowercase();
                catalog::search_matches(&name, query) && name.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(&first))
            })
            .map(|(app, _)| app)
            .collect();
        for (index, app) in apps.into_iter().enumerate() {
            let opens = found.iter().position(|suggestion| {
                matches!(suggestion, Suggestion::Action(option) if catalog::opened_app(&option.action) == Some(app.as_str()))
            });
            found.insert(opens.map_or(index, |opens| opens + 1), Suggestion::App(app));
        }
    }
    let none_shown = visible.is_empty();
    if none_shown {
        page.no_match = Some(format!("No gestures match \u{201c}{query}\u{201d}."));
    }
    page.add(None, apart.iter().map(|o| Row::option(option_shown(o, &gestures, query))).collect(), true);
    let heading = Some("Create New Gesture".to_string());
    // The user's own actions first.
    let mut rows: Vec<Row> = without_gesture(&config.own_actions, &gestures)
        .filter_map(|own| own_shown(own, &options))
        .filter(|shown| catalog::search_matches(&shown.name, query))
        .map(Row::option)
        .collect();
    rows.extend(found.iter().map(|s| suggestion_row(s, &gestures, query, &config.gestures_paused)));
    let none_found = rows.is_empty();
    page.add(heading, rows, false);
    if none_shown && none_found && apart.is_empty() {
        page.empty = Some(("Nothing Found".to_string(), Some("Try different words.".to_string())));
    }
    Ok(page)
}

/// The first page in the sidebar, of every gesture made, without categories.
const GESTURES_PAGE_TITLE: &str = "Your Gestures";

/// The Gestures window's sidebar: how many gestures there are, for "Your Gestures", then the
/// categories, each with how many gestures are in it, as the Linux app lists them.
#[derive(Serialize)]
pub struct Sidebar {
    pub all: usize,
    pub categories: Vec<SidebarCategory>,
}

#[derive(Serialize)]
pub struct SidebarCategory {
    pub category: Category,
    pub name: &'static str,
    pub symbol: &'static str,
    pub count: usize,
}

pub fn sidebar() -> Result<Sidebar, String> {
    let config = load()?;
    let gestures: Vec<Gesture> = config.gestures.iter().filter(|g| !g.is_deleted).cloned().collect();
    let options = catalog::options();
    let categories = catalog::sidebar_categories(&options, &gestures)
        .into_iter()
        .map(|(category, count)| SidebarCategory { category, name: category.name(), symbol: category.symbol(), count })
        .collect();
    Ok(Sidebar { all: gestures.len(), categories })
}

/// A category's or an app's page with only the rows that match its own search, under their
/// headings. The row that reads an app's menus is left out while searching.
fn searched(mut page: Page, query: &str) -> Page {
    let query = query.trim();
    if query.is_empty() {
        return page;
    }
    let matches = |row: &Row| match (&row.gesture, &row.option) {
        (Some(gesture), _) => catalog::search_matches(&gesture.title, query) || catalog::search_matches(&gesture.description, query),
        (None, Some(option)) => catalog::search_matches(&option.name, query),
        _ => false,
    };
    for section in &mut page.sections {
        section.rows.retain(|row| matches(row));
    }
    page.sections.retain(|section| !section.rows.is_empty());
    if page.sections.is_empty() {
        page.empty = Some(("Nothing Found".to_string(), Some("Try different words.".to_string())));
    }
    page
}

/// A category's page: each action, with its gesture's drawing if it has one, in the order they're
/// offered. The rows that make one's own, like a command, come first, apart. What was made with them
/// starts the list, with a gesture or not, by name, so a row stays in its place when it gets one.
/// "Actions inside Apps" lists the apps instead, each opening its own page.
fn category_page(
    category: Category,
    gestures: &[Gesture],
    options: &[ActionOption],
    paused: &[String],
    own_actions: &[OwnAction],
) -> Page {
    let mut page = Page { title: Some(category.name().to_string()), symbol: Some(category.symbol()), ..Page::default() };
    if category == Category::InsideApps {
        let rows = catalog::installed_apps()
            .into_iter()
            .map(|(app, name)| Row::option(app_shown(&app, format!("Actions inside {name}"), gestures, paused)))
            .collect();
        page.add(None, rows, false);
        return page;
    }
    // Every action, those with a gesture too, as a gesture shows on its action's row.
    let found = catalog::find_suggestions(options, &[], "");
    let gestures_in = catalog::gestures_by_category(gestures, options);
    let (apart, found) = catalog::arrange_suggestions(found, false, Some(category), &gestures_in);
    let mut left: Vec<Gesture> =
        gestures.iter().filter(|g| catalog::gesture_category(g, options) == Some(category)).cloned().collect();

    let mut apart_rows = Vec::new();
    let mut rows = Vec::new();
    for option in &apart {
        apart_rows.push(Row::option(option_shown(option, gestures, "")));
        let made = take_gestures(&mut left, |g| g.actions.first().is_some_and(|action| catalog::action_matches(action, option)));
        rows.extend(made.iter().map(|g| Row::gesture(g, options, false)));
        let its = without_gesture(own_actions, gestures)
            .filter(|own| own.apps.is_empty() && made_with(own, options).is_some_and(|with| with.key() == option.key()));
        rows.extend(its.filter_map(|own| own_shown(own, options)).map(Row::option));
    }
    rows.sort_by_key(|row| match (&row.gesture, &row.option) {
        (Some(gesture), _) => gesture.keys.as_ref().unwrap_or(&gesture.title).to_lowercase(),
        (_, Some(option)) => option.name.to_lowercase(),
        _ => String::new(),
    });
    // The apps' own shortcuts are on their pages, which this leads to, after the custom shortcut,
    // as both are for shortcuts this page doesn't list.
    if category == Category::KeyboardShortcuts {
        let mut row = category_shown(Category::InsideApps, 0);
        row.name = "Shortcuts in Apps".to_string();
        apart_rows.push(Row::option(row));
    }
    // Wheels are made here, as custom shortcuts are on their page.
    if category == Category::Wheels {
        let mut row = category_shown(Category::Wheels, 0);
        row.key = "new-wheel".to_string();
        row.name = "New Wheel".to_string();
        row.category = None;
        row.opens_page = false;
        row.creates_new = true;
        apart_rows.push(Row::option(row));
    }
    page.add(None, apart_rows, true);

    for suggestion in &found {
        match suggestion {
            Suggestion::Action(option) => {
                let its = take_gestures(&mut left, |g| g.actions.first().is_some_and(|action| catalog::is_action_of(action, option)));
                if its.is_empty() {
                    rows.push(Row::option(option_shown(option, gestures, "")));
                }
                rows.extend(its.iter().map(|g| Row::gesture(g, options, false)));
            }
            other => rows.push(suggestion_row(other, gestures, "", paused)),
        }
    }
    // On Keyboard Shortcuts the user's own shortcuts are listed with the others, by name, rather
    // than first.
    if category == Category::KeyboardShortcuts {
        sort_by_name(&mut rows);
    }
    // Any whose action isn't offered here, last.
    rows.extend(left.iter().map(|g| Row::gesture(g, options, false)));
    page.add(None, rows, false);
    page
}

/// An app's page, as the Linux app's: the shortcuts in the app's menus, each menu under its title,
/// each with its gesture's drawing if it has one, then a shortcut its menus don't list and an
/// advanced action, each named for it, and the other gestures made inside it.
fn app_page(app: &str, gestures: &[Gesture], options: &[ActionOption], own_actions: &[OwnAction]) -> Page {
    app_page_with(app, gestures, options, crate::menus::shortcuts_of(app), own_actions)
}

/// An app's page, with the shortcuts read from its menus, or None if they never were.
fn app_page_with(
    app: &str,
    gestures: &[Gesture],
    options: &[ActionOption],
    menus: Option<Vec<crate::menus::Section>>,
    own_actions: &[OwnAction],
) -> Page {
    let name = catalog::app_name(app);
    let mut page = Page { title: Some(format!("Actions inside {name}")), app: Some(app.to_string()), ..Page::default() };
    let mut inside: Vec<Gesture> = gestures_inside(gestures, app).cloned().collect();
    let custom = options.iter().find(|o| catalog::is_custom_shortcut(o));
    page.menus_read = Some(menus.is_some());
    let reads_menus = Row { reads_menus: true, ..Row::default() };
    // Until they're read, reading them is what the page is for, so it comes first. Then it's one
    // more thing to do on the page, with the others.
    if menus.is_none() {
        page.add(None, vec![reads_menus.clone()], false);
    }
    // Only the app's own shortcuts, once its menus are read: until then, the page doesn't guess.
    for menu in menus.unwrap_or_default() {
        let mut rows = Vec::new();
        for shortcut in &menu.shortcuts {
            let its = take_gestures(&mut inside, |g| {
                matches!(g.actions.first(), Some(ActionType::Keypress(keys)) if catalog::same_keys(keys, &shortcut.keys))
            });
            // A standard shortcut, like Copy, is in "Keyboard Shortcuts", whose gestures
            // work in every app, so it's only here once it has a gesture made inside it.
            if its.is_empty() && catalog::standard_shortcut_name(&shortcut.keys).is_some() {
                continue;
            }
            if its.is_empty() {
                if let Some(custom) = custom {
                    rows.push(Row::option(OptionShown {
                        name: with_keys(&shortcut.title, &shortcut.keys),
                        apps: vec![app.to_string()],
                        detail: Some(shortcut.keys.clone()),
                        creates_new: false,
                        ..option_shown(custom, gestures, "")
                    }));
                }
            }
            rows.extend(its.iter().map(|g| Row::gesture(g, options, false)));
        }
        if !rows.is_empty() {
            page.sections.push(Section { heading: Some(menu.title), rows, apart: false, minor: true });
        }
    }
    // The action templates for this app, like Finder's for the selected files, first, as on Linux,
    // each with its gesture's drawing if it has one.
    let templates: Vec<Row> = crate::action_templates::load()
        .into_iter()
        .filter(|template| template.is_for(app, ""))
        .flat_map(|template| {
            let action = ActionType::Template(template.id.clone());
            let its = take_gestures(&mut inside, |g| g.actions.first() == Some(&action));
            if its.is_empty() {
                let option = catalog::ActionOption { action, name: template.name.clone(), category: Category::Advanced };
                vec![Row::option(OptionShown { apps: vec![app.to_string()], ..option_shown(&option, gestures, "") })]
            } else {
                its.iter().map(|g| Row::gesture(g, options, false)).collect()
            }
        })
        .collect();
    if !templates.is_empty() {
        page.sections.insert(0, Section { heading: None, rows: templates, apart: false, minor: false });
    }
    let read = page.menus_read == Some(true);
    let mut rows: Vec<Row> = options
        .iter()
        .filter(|o| catalog::is_custom_shortcut(o) || catalog::is_advanced(o))
        .map(|o| {
            Row::option(OptionShown {
                name: format!("{} on {name}", o.name),
                apps: vec![app.to_string()],
                ..option_shown(o, gestures, "")
            })
        })
        .collect();
    if read {
        rows.push(reads_menus);
    }
    rows.extend(inside.iter().map(|g| Row::gesture(g, options, false)));
    let its = without_gesture(own_actions, gestures).filter(|own| own.apps.iter().any(|other| other == app));
    rows.extend(its.filter_map(|own| own_shown(own, options)).map(Row::option));
    page.add(None, rows, true);
    page
}

/// The apps gestures are disabled in while they're in front, by their bundle IDs.
pub fn paused_apps() -> Result<Vec<String>, String> {
    Ok(load()?.gestures_paused)
}

/// Disables gestures in an app, or enables them there again.
pub fn set_paused(app: &str, paused: bool) -> Result<(), String> {
    let mut config = load()?;
    config.gestures_paused.retain(|other| other != app);
    if paused {
        config.gestures_paused.push(app.to_string());
    }
    config.save_to_file().map_err(|e| format!("Couldn't save the change: {e}"))
}

/// The gesture an action already has in the same apps, which making a new one for it opens
/// instead, as an action has one gesture. With an ID, that gesture as it's kept now.
pub fn existing(edited: &Edited) -> Result<Option<Shown>, String> {
    let options = catalog::options();
    let option = find_option(&edited.option, &options)?;
    let Ok(action) = action_for(&option, &edited.detail, edited.variables) else { return Ok(None) };
    let mut apps = edited.apps.clone();
    apps.sort();
    let config = load()?;
    if let Some(id) = &edited.id {
        return Ok(config.gestures.iter().find(|g| !g.is_deleted && g.id == *id).map(|g| shown(g, &options)));
    }
    Ok(config
        .gestures
        .iter()
        .find(|g| {
            let mut its_apps = g.apps.clone();
            its_apps.sort();
            !g.is_deleted && its_apps == apps && g.actions.first().is_some_and(|its| catalog::same_action(its, &action))
        })
        .map(|g| shown(g, &options)))
}

/// A gesture as the editor gives it back. Without an ID, it's a new one.
#[derive(Debug, Clone, Deserialize)]
pub struct Edited {
    pub id: Option<String>,
    /// The name typed, if one was; otherwise it's named after its action.
    #[serde(default)]
    pub name: String,
    pub option: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub variables: bool,
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub held: Held,
    #[serde(default)]
    pub apps: Vec<String>,
}

fn find_option(key: &str, options: &[ActionOption]) -> Result<ActionOption, String> {
    if let Some(option) = options.iter().find(|o| o.key() == key) {
        return Ok(option.clone());
    }
    // An action no longer offered, as a gesture from Linux may have, is kept as it is.
    let action = ActionType::from_string(key).ok_or("Choose an action first")?;
    Ok(ActionOption { name: action.get_description(), action, category: Category::Other })
}

/// Whether an option is named by the user: a custom shortcut, a command or an advanced action can't
/// say what they're for.
pub fn has_own_name(option: &ActionOption) -> bool {
    catalog::is_open_ended(option)
}

/// The name a gesture gets from its action, as the Linux app's `get_default_gesture_name`.
/// The name a gesture gets when it isn't given one: a shortcut made inside one app is named as the
/// app's menus name it, as the Linux app names one after the app's own shortcut, and any other
/// after its action.
fn name_for(option: &ActionOption, detail: &str, apps: &[String]) -> String {
    match apps {
        [app] if catalog::is_custom_shortcut(option) && !detail.trim().is_empty() => crate::menus::title_for(app, detail.trim()),
        _ => None,
    }
    .unwrap_or_else(|| default_name(option, detail))
}

pub fn default_name(option: &ActionOption, detail: &str) -> String {
    let detail = detail.trim();
    match &option.action {
        ActionType::Keypress(keys) if detail.is_empty() || detail == keys => option.name.clone(),
        ActionType::Keypress(_) => catalog::labelled_shortcut_name(&option.name, detail),
        ActionType::Keyboard(steps) if steps.is_empty() => match parse_steps(detail).as_slice() {
            [KeyStep::Press(keys)] => catalog::labelled_shortcut_name(&option.name, keys),
            _ => option.name.clone(),
        },
        ActionType::Execute(_) if catalog::is_open_ended(option) && !detail.is_empty() => {
            format!("{} ({})", option.name, crate::config::short_command(detail))
        }
        ActionType::OpenFolder(location) if location.is_empty() && !detail.is_empty() => {
            format!("Open {}", crate::folders::folder_name(detail))
        }
        _ => option.name.clone(),
    }
}

/// What a gesture still needs before it can be saved, if anything.
pub fn missing(edited: &Edited) -> Option<&'static str> {
    if edited.points.len() < 2 {
        return Some("Draw the gesture first");
    }
    missing_in_action(edited)
}

/// What an action still needs before it can be saved, with a gesture or without one.
fn missing_in_action(edited: &Edited) -> Option<&'static str> {
    let options = catalog::options();
    let Ok(option) = find_option(&edited.option, &options) else { return Some("Choose an action first") };
    match &option.action {
        ActionType::Keyboard(steps) if steps.is_empty() && parse_steps(&edited.detail).is_empty() => {
            Some("Add a step to the advanced action first")
        }
        ActionType::Execute(command) if command.text.is_empty() && edited.detail.trim().is_empty() => {
            Some("Type the command to run first")
        }
        ActionType::Keypress(keys) if keys.is_empty() && edited.detail.trim().is_empty() => Some("Record the shortcut first"),
        ActionType::OpenFolder(location) if location.is_empty() && edited.detail.trim().is_empty() => {
            Some("Choose the folder first")
        }
        _ => None,
    }
}

/// The action saved for an option and what was filled in for it, as the Linux editor saves it.
fn action_for(option: &ActionOption, detail: &str, variables: bool) -> Result<ActionType, String> {
    let detail = detail.trim();
    Ok(match &option.action {
        // One shortcut is saved as one, as standard shortcuts and older gestures are.
        ActionType::Keyboard(steps) if steps.is_empty() => match parse_steps(detail).as_slice() {
            [] => return Err("Add a step to the advanced action first".to_string()),
            [KeyStep::Press(keys)] => ActionType::Keypress(keys.clone()),
            steps => ActionType::Keyboard(steps.to_vec()),
        },
        ActionType::Execute(command) if command.text.is_empty() => {
            ActionType::Execute(crate::command_variables::ShellCommand::new(detail, variables))
        }
        ActionType::Keypress(keys) => {
            let keys = if detail.is_empty() { keys.trim() } else { detail };
            if keys.is_empty() {
                return Err("Record the shortcut first".to_string());
            }
            crate::keycodes::parse_combo(keys).map_err(|e| format!("The shortcut can't be pressed: {e}"))?;
            ActionType::Keypress(keys.to_string())
        }
        ActionType::OpenFolder(location) if location.is_empty() => match detail {
            "" => return Err("Choose the folder first".to_string()),
            folder => ActionType::OpenFolder(folder.to_string()),
        },
        other => other.clone(),
    })
}

fn unique_name(name: &str, gestures: &[Gesture], own_id: Option<&str>) -> String {
    let taken = |candidate: &str| gestures.iter().any(|g| g.name == candidate && Some(g.id.as_str()) != own_id);
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|n| format!("{name} ({n})")).find(|candidate| !taken(candidate)).unwrap()
}

/// The path as saved, in whole points, like the Linux app saves it.
fn movement(points: &[Point2D]) -> String {
    simplify_points(points, SIMPLIFY_EPSILON)
        .iter()
        .map(|p| format!("{},{}", p.x.round() as i64, p.y.round() as i64))
        .collect::<Vec<_>>()
        .join(" ")
}

fn points_of(points: &[[f64; 2]]) -> Vec<Point2D> {
    points.iter().map(|[x, y]| Point2D { x: *x, y: *y }).collect()
}

/// Where a gesture saved is kept, to show it there: its name, its category, and the app whose page
/// it's on, when it's made inside one.
#[derive(Debug, Clone, Serialize)]
pub struct Saved {
    pub name: String,
    pub category: Option<Category>,
    pub app: Option<String>,
}

fn saved_at(gesture: &Gesture, options: &[ActionOption]) -> Saved {
    let category = catalog::gesture_category(gesture, options);
    // One made inside an app is on that app's page. One that opens an app is among the apps.
    let app = match (category, gesture.apps.as_slice()) {
        (Some(Category::InsideApps), [app]) => Some(app.clone()),
        _ => None,
    };
    Saved { name: gesture.name.clone(), category, app }
}

/// Saves a gesture, new or changed, and says where it's kept. A name made from the action yields
/// to one that's taken, with a number; only a name typed that's taken is an error.
pub fn save(edited: &Edited) -> Result<Saved, String> {
    if let Some(missing) = missing(edited) {
        return Err(missing.to_string());
    }
    let options = catalog::options();
    let option = find_option(&edited.option, &options)?;
    let action = action_for(&option, &edited.detail, edited.variables)?;
    let mut config = load()?;
    let own_id = edited.id.as_deref();
    let typed = edited.name.trim();
    let name = if typed.is_empty() {
        unique_name(&name_for(&option, &edited.detail, &edited.apps), &config.gestures, own_id)
    } else {
        if config.gestures.iter().any(|g| g.name == typed && Some(g.id.as_str()) != own_id) {
            return Err("Another gesture already has this name".to_string());
        }
        typed.to_string()
    };
    let points = points_of(&edited.points);
    let raw_movement = movement(&points);
    let parsed = crate::config::parse_points(&raw_movement);
    let modifiers: Modifiers = edited.held.into();
    let apps: Vec<String> = edited.apps.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
    match own_id.and_then(|id| config.gestures.iter_mut().find(|g| g.id == id)) {
        Some(gesture) => {
            // The user's own action it runs changes with it, or the old one would be offered again.
            if let Some(own) = config.own_actions.iter_mut().find(|own| is_gesture_of(gesture, own)) {
                own.action = action.to_string();
                if typed.is_empty() {
                    own.name.clear();
                } else if typed != gesture.name {
                    own.name = name.clone();
                }
            }
            gesture.name = name.clone();
            gesture.raw_movement = raw_movement;
            gesture.points = parsed;
            gesture.actions = vec![action];
            gesture.modifiers = modifiers;
            gesture.apps = apps;
        }
        None => config.gestures.push(Gesture {
            id: crate::config::generate_unique_id(),
            name: name.clone(),
            raw_movement,
            points: parsed,
            actions: vec![action],
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers,
            apps,
        }),
    }
    config.save_to_file().map_err(|e| format!("Couldn't save the gestures: {e}"))?;
    let gesture = config.gestures.iter().find(|g| g.name == name).ok_or("The gesture wasn't saved")?;
    Ok(saved_at(gesture, &options))
}

/// Gestures deleted, with where they were, for Undo, the last one last.
static DELETED: Mutex<Vec<(Gesture, usize)>> = Mutex::new(Vec::new());

/// Deletes a gesture right away, and gives back its name, as Undo brings it back.
pub fn delete(id: &str) -> Result<String, String> {
    let mut config = load()?;
    let position = config.gestures.iter().position(|g| g.id == id).ok_or("The gesture is gone already")?;
    let removed = config.gestures.remove(position);
    config.save_to_file().map_err(|e| format!("Couldn't save the gestures: {e}"))?;
    let name = removed.name.clone();
    if let Ok(mut deleted) = DELETED.lock() {
        deleted.push((removed, position));
    }
    Ok(name)
}

/// Puts a deleted gesture back where it was. Its name may have been taken since, and then it gets
/// a number, as a new gesture would.
pub fn restore(id: &str) -> Result<String, String> {
    let (mut gesture, position) = {
        let mut deleted = DELETED.lock().map_err(|e| e.to_string())?;
        let index = deleted.iter().position(|(g, _)| g.id == id).ok_or("There's nothing to undo")?;
        deleted.remove(index)
    };
    let mut config = load()?;
    if config.gestures.iter().any(|g| g.id == gesture.id) {
        return Ok(gesture.name);
    }
    gesture.name = unique_name(&gesture.name, &config.gestures, None);
    let name = gesture.name.clone();
    let position = position.min(config.gestures.len());
    config.gestures.insert(position, gesture);
    config.save_to_file().map_err(|e| format!("Couldn't save the gestures: {e}"))?;
    Ok(name)
}

/// The gesture a drawing could be taken for: one with the same keys held, in the same apps. One
/// for some apps and one for all of them don't conflict, as the app's own wins there.
pub fn similar(points: &[[f64; 2]], except: Option<&str>, held: Held, apps: &[String]) -> Option<String> {
    if points.len() < 2 {
        return None;
    }
    let config = load().ok()?;
    let modifiers: Modifiers = held.into();
    let same_apps = |other: &[String]| {
        other.is_empty() == apps.is_empty() && (apps.is_empty() || other.iter().any(|app| apps.contains(app)))
    };
    let templates: Vec<(String, Vec<Point2D>)> = config
        .gestures
        .iter()
        .filter(|g| !g.is_deleted && Some(g.id.as_str()) != except)
        .filter(|g| g.modifiers == modifiers && same_apps(&g.apps))
        .map(|g| (g.name.clone(), g.points.clone()))
        .collect();
    confused_with(&points_of(points), &templates)
}

/// The gesture a drawing runs, by its name, as gestures are found when they're drawn: of those
/// that work in every app, with the keys held. The welcome's test says it, and runs nothing.
pub fn recognized(points: &[[f64; 2]], held: Held) -> Option<String> {
    if points.len() < 2 {
        return None;
    }
    let config = load().ok()?;
    let modifiers: Modifiers = held.into();
    let templates: Vec<(String, Vec<Point2D>)> = config
        .gestures
        .iter()
        .filter(|g| !g.is_deleted && g.modifiers == modifiers && g.apps.is_empty())
        .map(|g| (g.name.clone(), g.points.clone()))
        .collect();
    match_gesture(&points_of(points), &templates)
}

/// An action the welcome offers for a first gesture: the action as a row offers it, its
/// category's name, and a shape that suits it, from the top left, as a gesture's points are.
#[derive(Debug, Clone, Serialize)]
pub struct FirstAction {
    pub option: OptionShown,
    pub category: String,
    pub shape: Vec<[f64; 2]>,
}

/// The actions the welcome offers for a first gesture, the ones most used: "Close Window", "Back"
/// and "Mission Control", each with a shape that's easy to draw.
pub fn first_actions() -> Result<Vec<FirstAction>, String> {
    let options = catalog::options();
    let config = load()?;
    let wanted: [(fn(&ActionType) -> bool, Vec<[f64; 2]>); 3] = [
        (|a| matches!(a, ActionType::Kill), vec![[0.0, 0.0], [0.0, 100.0], [100.0, 100.0]]),
        (|a| matches!(a, ActionType::Keypress(keys) if keys == "Super+bracketleft"), vec![[100.0, 0.0], [0.0, 0.0]]),
        (|a| matches!(a, ActionType::ShowOverview), vec![[0.0, 100.0], [0.0, 0.0]]),
    ];
    Ok(wanted
        .into_iter()
        .filter_map(|(is, shape)| {
            let option = options.iter().find(|o| is(&o.action))?;
            Some(FirstAction {
                option: option_shown(option, &config.gestures, ""),
                category: option.category.name().to_string(),
                shape,
            })
        })
        .collect())
}

/// What the editor shows for an option: its name, whether it has a name of its own, and the name
/// a gesture made from it gets.
#[derive(Debug, Clone, Serialize)]
pub struct OptionInfo {
    pub name: String,
    pub own_name: bool,
    pub default_name: String,
    /// What there is to fill in: "keys", "command", "steps", or nothing.
    pub detail: Option<&'static str>,
    /// Whether it's "Run Command in Shell" or "Advanced Action", which are filled in first.
    pub uses_editor: bool,
    pub works_here: bool,
    pub missing: Option<&'static str>,
    /// What the action itself still needs, whatever its drawing.
    pub missing_in_action: Option<&'static str>,
}

pub fn option_info(edited: &Edited) -> Result<OptionInfo, String> {
    let options = catalog::options();
    let option = find_option(&edited.option, &options)?;
    let detail = match &option.action {
        ActionType::Keypress(keys) if keys.is_empty() => Some("keys"),
        ActionType::Keyboard(steps) if steps.is_empty() => Some("steps"),
        ActionType::Execute(command) if command.text.is_empty() => Some("command"),
        _ => None,
    };
    Ok(OptionInfo {
        own_name: has_own_name(&option),
        default_name: name_for(&option, &edited.detail, &edited.apps),
        detail,
        uses_editor: matches!(detail, Some("command" | "steps")),
        // What it will do once filled in, as one waiting for its keys or steps does nothing yet.
        works_here: action_for(&option, &edited.detail, edited.variables)
            .map_or(true, |action| catalog::works_here(&action)),
        missing: missing(edited),
        missing_in_action: missing_in_action(edited),
        name: option.name,
    })
}

/// A custom action's steps, read from and written to their text, for the steps editor.
pub fn steps_of(text: &str) -> Vec<KeyStep> {
    parse_steps(text)
}

pub fn steps_text(steps: &[KeyStep]) -> String {
    format_steps(steps)
}

/// An action template as the window that customizes it shows it.
#[derive(Debug, Serialize)]
pub struct TemplateShown {
    pub name: String,
    pub description: String,
    /// Its steps, as their text.
    pub steps: String,
    /// The steps Gestos has for it, as their text, if it comes with Gestos.
    pub default_steps: Option<String>,
}

pub fn template_shown(id: &str) -> Result<TemplateShown, String> {
    load()?;
    let template = crate::action_templates::find(id).ok_or("That action is no longer there")?;
    Ok(TemplateShown {
        name: template.name,
        description: template.description,
        steps: format_steps(&template.steps),
        default_steps: crate::action_templates::installed(id).map(|(template, _)| format_steps(&template.steps)),
    })
}

/// An action template's steps, as the window that customizes it gives them.
#[derive(Debug, Deserialize)]
pub struct TemplateEdited {
    pub id: String,
    pub steps: String,
}

/// Saves an action template's steps, for every gesture that runs it. Customized ones are kept as
/// the user's own template in place of Gestos's. With the steps Gestos has, that one is removed,
/// so that updates to Gestos's reach it again.
pub fn save_template(edited: &TemplateEdited) -> Result<bool, String> {
    let mut config = load()?;
    let steps = parse_steps(&edited.steps);
    if steps.is_empty() {
        return Err("Add a step first".to_string());
    }
    let installed = crate::action_templates::installed(&edited.id);
    if installed.as_ref().is_some_and(|(template, _)| format_steps(&template.steps) == format_steps(&steps)) {
        config.action_templates.remove(&edited.id);
    } else {
        // From the user's own, if there's one, as it may have another name.
        let text = config.action_templates.get(&edited.id).cloned().or(installed.map(|(_, text)| text));
        let text = crate::action_templates::with_steps(&text.ok_or("That action is no longer there")?, &steps)?;
        config.action_templates.insert(edited.id.clone(), text);
    }
    config.save_to_file().map_err(|e| format!("Couldn't save the action: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(key: &str) -> ActionOption {
        find_option(key, &catalog::options()).unwrap()
    }

    #[test]
    fn other_folder_opens_the_folder_chosen_and_is_named_after_it() {
        let other = option("open-folder");
        assert_eq!(other.name, "Other Folder");
        assert_eq!(default_name(&other, "/Users/me/My Projects"), "Open My Projects");
        assert_eq!(
            action_for(&other, "/Users/me/My Projects", false),
            Ok(ActionType::OpenFolder("/Users/me/My Projects".to_string()))
        );
        assert!(action_for(&other, " ", false).is_err());
    }

    fn made(name: &str, action: ActionType, apps: &[&str]) -> Gesture {
        Gesture {
            id: name.to_string(),
            name: name.to_string(),
            raw_movement: String::new(),
            points: vec![Point2D { x: 0.0, y: 0.0 }, Point2D { x: 10.0, y: 0.0 }],
            actions: vec![action],
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Default::default(),
            apps: apps.iter().map(|app| app.to_string()).collect(),
        }
    }

    fn titles(page: &Page) -> Vec<String> {
        page.sections
            .iter()
            .flat_map(|section| &section.rows)
            .map(|row| match (&row.gesture, &row.option) {
                (Some(gesture), _) => format!("gesture {}", gesture.title),
                (_, Some(option)) => option.name.clone(),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn a_gesture_shows_on_its_actions_row_in_its_category() {
        let options = catalog::options();
        let page = category_page(Category::Windows, &[made("Close Window", ActionType::Kill, &[])], &options, &[], &[]);
        let titles = titles(&page);
        assert!(titles.contains(&"gesture Close Window".to_string()));
        assert!(!titles.contains(&"Close Window".to_string()));
        assert!(titles.contains(&"Minimize".to_string()));
    }

    #[test]
    fn a_gesture_made_inside_an_app_is_on_its_page() {
        let options = catalog::options();
        let inside = made("New Tab", ActionType::Keypress("Super+T".to_string()), &["com.apple.Safari"]);
        assert_eq!(catalog::gesture_category(&inside, &options), Some(Category::InsideApps));
        let page = app_page_with("com.apple.Safari", &[inside.clone()], &options, None, &[]);
        assert!(page.sections.iter().flat_map(|s| &s.rows).any(|row| row.gesture.as_ref().is_some_and(|g| g.id == inside.id)));
        // Not on its action's category's page.
        let shortcuts = category_page(Category::KeyboardShortcuts, &[inside], &options, &[], &[]);
        assert!(!titles(&shortcuts).iter().any(|title| title.starts_with("gesture")));
    }

    #[test]
    fn mac_templates_are_the_same_after_the_steps_editor() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("action-templates");
        for entry in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let template = crate::action_templates::from_text(&text).unwrap();
            let steps = parse_steps(&format_steps(&template.steps));
            let saved = crate::action_templates::with_steps(&text, &steps).unwrap();
            assert_eq!(crate::action_templates::from_text(&saved).unwrap(), template, "{}", template.id);
        }
    }

    fn own(action: &str, name: &str, apps: &[&str]) -> OwnAction {
        OwnAction { action: action.into(), name: name.into(), apps: apps.iter().map(|app| app.to_string()).collect() }
    }

    #[test]
    fn an_action_made_is_offered_until_it_has_a_gesture() {
        let options = catalog::options();
        let safari = "com.apple.Safari";
        let all = [
            own("keypress Super+Shift+K", "", &[]),
            own("keypress Super+Shift+J", "Jump", &[safari]),
            own("exec-with-variables echo \"$1\"", "", &[]),
            own("keyboard press Super+C wait 200 press Super+V", "Twice", &[]),
        ];
        let offered = |page: &Page| -> Vec<(String, String, bool)> {
            let rows = page.sections.iter().flat_map(|section| &section.rows).filter_map(|row| row.option.as_ref());
            rows.filter(|o| o.own.is_some())
                .inspect(|o| assert!(!o.creates_new))
                .map(|o| (o.key.clone(), o.detail.clone().unwrap(), o.variables))
                .collect()
        };
        let category = |category, gestures: &[Gesture]| offered(&category_page(category, gestures, &options, &[], &all));
        let shortcuts = |gestures: &[Gesture]| category(Category::KeyboardShortcuts, gestures);
        assert_eq!(shortcuts(&[]), [("keypress".to_string(), "Super+Shift+K".to_string(), false)]);
        // Keys in another order are the same shortcut, but not in one app only.
        let keys = || ActionType::Keypress("Shift+Super+K".to_string());
        assert!(shortcuts(&[made("K", keys(), &[])]).is_empty());
        assert_eq!(shortcuts(&[made("K", keys(), &[safari])]).len(), 1);
        let page = app_page_with(safari, &[], &options, None, &all);
        assert_eq!(offered(&page).len(), 1);
        assert!(titles(&page).contains(&"Jump (⇧⌘J)".to_string()));

        // In the list with the others, not with the rows that make them, and in the same place
        // once one has a gesture.
        let places = |gestures: &[Gesture]| -> Vec<(bool, usize)> {
            let page = category_page(Category::Advanced, gestures, &options, &[], &all);
            let rows = page.sections.iter().flat_map(|section| section.rows.iter().enumerate().map(|(i, row)| (section.apart, i, row)));
            rows.filter(|(_, _, row)| row.gesture.is_some() || row.option.as_ref().is_some_and(|o| o.own.is_some()))
                .map(|(apart, i, _)| (apart, i))
                .collect()
        };
        assert_eq!(places(&[]), [(false, 0), (false, 1)]);
        let run = || ActionType::from_string(&all[2].action).unwrap();
        assert_eq!(places(&[made("Run", run(), &[])]), [(false, 0), (false, 1)]);

        let advanced = category(Category::Advanced, &[]);
        assert_eq!(advanced.len(), 2);
        assert!(advanced.contains(&("exec".to_string(), "echo \"$1\"".to_string(), true)));
        assert_eq!(category(Category::Advanced, &[made("Run", run(), &[])]).len(), 1);
    }

    #[test]
    fn own_actions_are_added_changed_and_deleted() {
        let mut all = Vec::new();
        let mut change = |old: Option<&str>, new: Option<&str>| {
            replace_own(&mut all, old.map(|a| own(a, "", &[])).as_ref(), new.map(|a| own(a, "", &[])));
            all.iter().map(|its| its.action.clone()).collect::<Vec<_>>()
        };
        change(None, Some("keypress Super+J"));
        assert_eq!(change(None, Some("exec ls")), ["keypress Super+J", "exec ls"]);
        assert_eq!(change(None, Some("keypress super+j")).len(), 2);
        assert_eq!(change(Some("keypress Super+J"), Some("exec pwd")), ["exec pwd", "exec ls"]);
        // Only how it's given what's copied changes.
        assert_eq!(change(Some("exec ls"), Some("exec-with-variables ls")), ["exec pwd", "exec-with-variables ls"]);
        assert_eq!(change(Some("exec pwd"), Some("exec ls")), ["exec ls"]);
        assert!(change(Some("exec ls"), None).is_empty());
    }

    #[test]
    fn only_rows_that_make_something_new_say_so() {
        let options = catalog::options();
        let new_ones = |page: &Page| -> Vec<String> {
            let rows = page.sections.iter().flat_map(|section| &section.rows);
            rows.filter_map(|row| row.option.as_ref()).filter(|o| o.creates_new).map(|o| o.name.clone()).collect()
        };
        assert_eq!(new_ones(&category_page(Category::Wheels, &[], &options, &[], &[])), ["New Wheel"]);
        let shortcuts = category_page(Category::KeyboardShortcuts, &[], &options, &[], &[]);
        assert_eq!(new_ones(&shortcuts).len(), 1, "{:?}", new_ones(&shortcuts));
        assert!(new_ones(&category_page(Category::Windows, &[], &options, &[], &[])).is_empty());
    }

    #[test]
    fn the_keyboard_shortcuts_page_leads_to_the_apps_shortcuts() {
        let page = category_page(Category::KeyboardShortcuts, &[], &catalog::options(), &[], &[]);
        let apart = page.sections.iter().find(|section| section.apart).unwrap();
        let last = apart.rows.last().and_then(|row| row.option.as_ref()).unwrap();
        assert_eq!(last.name, "Shortcuts in Apps");
        assert_eq!(last.category, Some(Category::InsideApps));
    }

    #[test]
    fn gestures_in_several_categories_are_grouped_by_them() {
        let options = catalog::options();
        let gestures = [made("Close Window", ActionType::Kill, &[]), made("Volume Up", ActionType::VolumeUp, &[])];
        let groups = by_category(&gestures, &options).unwrap();
        assert_eq!(groups.iter().map(|(c, _)| *c).collect::<Vec<_>>(), [Category::Windows, Category::SoundAndMedia]);
        assert!(by_category(&gestures[..1], &options).is_none());
    }

    #[test]
    fn a_custom_shortcut_shows_its_keys_unless_its_named() {
        let options = catalog::options();
        let plain = shown(&made("Custom Keyboard Shortcut (⌘K)", ActionType::Keypress("Super+K".to_string()), &[]), &options);
        assert!(plain.keys.is_some());
        let named = shown(&made("Clear Log", ActionType::Keypress("Super+K".to_string()), &[]), &options);
        assert_eq!((named.keys, named.title.as_str()), (None, "Clear Log (⌘K)"));
        // Whether it has a gesture or not, and never twice.
        let without = own_shown(&own("keypress Super+K", "Clear Log", &[]), &options).unwrap();
        assert_eq!(without.name, "Clear Log (⌘K)");
        assert_eq!(with_keys("Clear Log (⌘K)", "Super+K"), "Clear Log (⌘K)");
        assert_eq!(with_keys("⌘K", "Super+K"), "⌘K");
    }

    #[test]
    fn a_command_shows_its_name_if_it_has_one() {
        let options = catalog::options();
        let run = |name: &str| shown(&made(name, ActionType::from_string("exec ls -l").unwrap(), &[]), &options);
        assert_eq!((run("List Files").title.as_str(), run("List Files").named), ("List Files", true));
        let plain = run("Run Command in Shell (ls -l)");
        assert_eq!((plain.title.as_str(), plain.named), ("Run ls -l", false));
        let named = own_shown(&own("exec ls -l", "List Files", &[]), &options).unwrap();
        assert_eq!(named.name, "List Files");
    }

    #[test]
    fn an_apps_menus_list_its_shortcuts_until_one_has_a_gesture() {
        use crate::menus::{Section as Menu, Shortcut};
        let options = catalog::options();
        let menus = || {
            Some(vec![Menu {
                title: "File".to_string(),
                shortcuts: vec![
                    Shortcut { title: "New Tab".to_string(), keys: "Super+T".to_string() },
                    Shortcut { title: "Close Tab".to_string(), keys: "Super+W".to_string() },
                ],
            }])
        };
        let page = app_page_with("com.apple.Safari", &[], &options, menus(), &[]);
        let file = &page.sections[0];
        assert_eq!((file.heading.as_deref(), file.minor), (Some("File"), true));
        let new_tab = file.rows[0].option.as_ref().unwrap();
        assert_eq!((new_tab.name.as_str(), new_tab.detail.as_deref()), ("New Tab (⌘T)", Some("Super+T")));
        assert_eq!(new_tab.apps, ["com.apple.Safari"]);
        // Close Tab's ⌘W is the standard Close, which works in every app, so it isn't offered here.
        assert_eq!(file.rows.len(), 1);

        let made = made("New Tab", ActionType::Keypress("Super+T".to_string()), &["com.apple.Safari"]);
        let page = app_page_with("com.apple.Safari", &[made], &options, menus(), &[]);
        assert!(page.sections[0].rows[0].gesture.is_some());
        // It's on its shortcut's row, not again among the other gestures inside the app.
        assert!(page.sections.iter().skip(1).all(|s| s.rows.iter().all(|r| r.gesture.is_none())));
        // Reading them comes first until they're read, then with the other things to do.
        let unread = app_page_with("com.apple.Safari", &[], &options, None, &[]);
        assert!(unread.sections[0].rows[0].reads_menus);
        // Until then, no shortcuts are offered, as the app may not have them.
        assert!(unread.sections.iter().all(|section| section.heading.as_deref() != Some("File")));
        assert!(unread.sections.iter().flat_map(|section| &section.rows).all(|row| row.option.as_ref().is_none_or(|o| o.detail.as_deref() != Some("Super+T"))));
        let read = app_page_with("com.apple.Safari", &[], &options, menus(), &[]);
        assert!(!read.sections[0].rows[0].reads_menus);
        assert!(read.sections.last().unwrap().rows.iter().any(|row| row.reads_menus));
    }

    #[test]
    fn saves_drawings_in_whole_points_without_needless_ones() {
        let line: Vec<Point2D> = (0..=50).map(|i| Point2D { x: i as f64 * 2.0, y: 0.3 }).collect();
        assert_eq!(movement(&line), "0,0 100,0");
    }

    #[test]
    fn names_gestures_after_their_action_as_linux_does() {
        assert_eq!(default_name(&option("workspace-right"), ""), "Workspace Right");
        assert_eq!(default_name(&option("keypress"), "Super+K"), "Custom Keyboard Shortcut (⌘K)");
        assert_eq!(default_name(&option("keyboard"), "press Super+K"), "Advanced Action (⌘K)");
        assert_eq!(default_name(&option("exec"), "open -a Notes"), "Run Command in Shell (open -a Notes)");
    }

    #[test]
    fn a_taken_name_made_from_the_action_gets_a_number() {
        let gesture = |id: &str, name: &str| Gesture {
            id: id.into(),
            name: name.into(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: Vec::new(),
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Default::default(),
            apps: Vec::new(),
        };
        let gestures = [gesture("a", "Copy"), gesture("b", "Copy (2)")];
        assert_eq!(unique_name("Copy", &gestures, None), "Copy (3)");
        assert_eq!(unique_name("Copy", &gestures, Some("a")), "Copy");
    }

    #[test]
    fn one_step_that_presses_keys_is_saved_as_a_shortcut() {
        let saved = action_for(&option("keyboard"), "press Super+K", false).unwrap();
        assert_eq!(saved, ActionType::Keypress("Super+K".into()));
    }

    #[test]
    fn says_what_a_gesture_still_needs() {
        let edited = |option: &str, detail: &str, points: usize| Edited {
            id: None,
            name: String::new(),
            option: option.into(),
            detail: detail.into(),
            variables: false,
            points: vec![[0.0, 0.0]; points],
            held: Held::default(),
            apps: Vec::new(),
        };
        assert_eq!(missing(&edited("kill", "", 0)), Some("Draw the gesture first"));
        assert_eq!(missing(&edited("keypress", "", 5)), Some("Record the shortcut first"));
        assert_eq!(missing(&edited("exec", " ", 5)), Some("Type the command to run first"));
        assert_eq!(missing(&edited("kill", "", 5)), None);
    }

    #[test]
    fn a_search_names_what_it_makes() {
        assert_eq!(name_from_search("new tab", "Custom Keyboard Shortcut").as_deref(), Some("New tab"));
        assert_eq!(name_from_search("custom", "Custom Keyboard Shortcut"), None);
    }

    #[test]
    fn keys_held_go_both_ways() {
        let held = Held { control: true, option: false, shift: true, command: true };
        let modifiers: Modifiers = held.into();
        assert_eq!(Held::from(modifiers), held);
    }

    #[test]
    fn only_run_command_and_advanced_action_use_the_editor() {
        let info = |option: &str| {
            option_info(&Edited {
                id: None,
                name: String::new(),
                option: option.into(),
                detail: String::new(),
                variables: false,
                points: Vec::new(),
                held: Held::default(),
                apps: Vec::new(),
            })
            .unwrap()
        };
        assert!(info("exec").uses_editor);
        assert!(info("keyboard").uses_editor);
        assert!(!info("keypress").uses_editor);
        assert!(!info("keypress Super+C").uses_editor);
        assert!(!info("kill").uses_editor);
    }
}

#[cfg(test)]
mod typed_round_trip {
    use super::*;

    #[test]
    fn typed_text_comes_back_as_it_was_written() {
        for text in ["hello ", "two\nlines", "line\n", " lead", "quote \" and \\ slash", "{{clipboard}} x"] {
            let steps = vec![KeyStep::Type(crate::command_variables::TypedText::new(text, true))];
            let back = steps_of(&steps_text(&steps));
            assert_eq!(back, steps, "{text:?}");
        }
    }
}
