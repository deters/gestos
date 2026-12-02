//! The Gestures window's pages, and saving, deleting and restoring gestures, as the Linux app's
//! `main_window.rs` and `editor.rs` do, in `gestos.yaml`.

use crate::catalog::{self, ActionOption, Category, Suggestion};
use crate::config::{ActionType, Configuration, Gesture};
use crate::key_steps::{format_steps, parse_steps, KeyStep};
use crate::modifiers::Modifiers;
use crate::protractor::{confused_with, simplify_points, Point2D};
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

fn load() -> Result<Configuration, String> {
    crate::gestures::make_starter_file();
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
    /// A category's row opens its page rather than making a gesture.
    pub category: Option<Category>,
    /// The apps a gesture made from it starts in, as on an app's page.
    pub apps: Vec<String>,
}

fn option_shown(option: &ActionOption, gestures: &[Gesture], query: &str) -> OptionShown {
    // An advanced action or a keyboard shortcut made from a search is named after it.
    let from_search = name_from_search(query, &option.name);
    let name = match (&from_search, catalog::is_advanced(option), catalog::is_custom_shortcut(option)) {
        (Some(name), true, _) => format!("Create Advanced Action: \u{201c}{name}\u{201d}"),
        (Some(name), _, true) => format!("Create Keyboard Shortcut: \u{201c}{name}\u{201d}"),
        _ => option.name.clone(),
    };
    let app = catalog::opened_app(&option.action).map(str::to_string);
    let count = app.as_deref().map_or(0, |app| gestures_for_app(gestures, app));
    OptionShown { key: option.key(), name, symbol: option.category.symbol(), app, count, category: None, apps: Vec::new() }
}

fn category_shown(category: Category, count: usize) -> OptionShown {
    OptionShown {
        key: String::new(),
        name: category.name().to_string(),
        symbol: category.symbol(),
        app: None,
        count,
        category: Some(category),
        apps: Vec::new(),
    }
}

/// A gesture as a row and the editor show it.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub id: String,
    pub name: String,
    pub points: Vec<[f64; 2]>,
    pub held: Held,
    pub apps: Vec<String>,
    /// What it does, under its name.
    pub description: String,
    /// Its keys, as keycaps, for a shortcut shown by them.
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
fn describe(action: &ActionType, options: &[ActionOption]) -> String {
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

fn shown(gesture: &Gesture, options: &[ActionOption]) -> Shown {
    let action = gesture.actions.first().cloned().unwrap_or(ActionType::Abort);
    let (option, detail, variables) = editing_option(gesture, options);
    let keys = match &action {
        ActionType::Keypress(keys) if catalog::standard_shortcut_name(keys).as_deref() != Some(gesture.name.as_str()) => {
            crate::keycodes::label(keys)
        }
        _ => None,
    };
    let app = catalog::first_app(&action).map(str::to_string).or_else(|| match (&action, gesture.apps.as_slice()) {
        (ActionType::Keypress(_), [app]) => Some(app.clone()),
        _ => None,
    });
    let category = catalog::gesture_category(gesture, options).unwrap_or(Category::Other);
    Shown {
        id: gesture.id.clone(),
        name: gesture.name.clone(),
        points: gesture.points.iter().map(|p| [p.x, p.y]).collect(),
        held: gesture.modifiers.into(),
        apps: gesture.apps.clone(),
        description: describe(&action, options),
        keys,
        symbol: category.symbol(),
        app,
        works_here: catalog::works_here(&action),
        option: option.key(),
        option_name: option.name,
        detail,
        variables,
    }
}

fn gestures_for_app(gestures: &[Gesture], app: &str) -> usize {
    gestures.iter().filter(|g| !g.is_deleted && is_for_app(g, app)).count()
}

/// Whether a gesture is made for an app: only for it, or to open it first.
fn is_for_app(gesture: &Gesture, app: &str) -> bool {
    gesture.apps.iter().any(|id| id == app) || gesture.actions.first().and_then(catalog::first_app) == Some(app)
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

/// A list of gestures under its heading.
#[derive(Debug, Clone, Serialize)]
pub struct GestureGroup {
    pub heading: Option<String>,
    pub gestures: Vec<Shown>,
}

/// A list of actions under its heading. `apart` lists are the ones made one's own, set apart.
#[derive(Debug, Clone, Serialize)]
pub struct OptionGroup {
    pub heading: Option<String>,
    pub options: Vec<OptionShown>,
    pub apart: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Page {
    pub title: Option<String>,
    pub symbol: Option<&'static str>,
    pub app: Option<String>,
    pub gestures: Vec<GestureGroup>,
    pub options: Vec<OptionGroup>,
    /// What an empty page says: its title and description.
    pub empty: Option<(String, Option<String>)>,
    /// What a search that found no gestures says, above the actions it found.
    pub no_match: Option<String>,
}

/// Gestures by the app they're for, those for every app first, then each app's by its name, or
/// None when they're all for the same, which needs no grouping.
fn by_app(gestures: Vec<Shown>) -> Vec<GestureGroup> {
    let mut groups: Vec<(Option<String>, Vec<Shown>)> = Vec::new();
    for gesture in gestures {
        let app = gesture.apps.first().cloned();
        match groups.iter_mut().find(|(other, _)| *other == app) {
            Some((_, in_it)) => in_it.push(gesture),
            None => groups.push((app, vec![gesture])),
        }
    }
    if groups.len() < 2 {
        return groups.into_iter().map(|(_, gestures)| GestureGroup { heading: None, gestures }).collect();
    }
    groups.sort_by_cached_key(|(app, _)| app.as_ref().map(|app| catalog::app_name(app).to_lowercase()));
    groups
        .into_iter()
        .map(|(app, gestures)| GestureGroup {
            heading: Some(match app {
                Some(app) => format!("Gestures inside {}", catalog::app_name(&app)),
                None => "Gestures".to_string(),
            }),
            gestures,
        })
        .collect()
}

fn suggestion_shown(suggestion: &Suggestion, gestures: &[Gesture], query: &str) -> OptionShown {
    match suggestion {
        Suggestion::Action(option) => option_shown(option, gestures, query),
        Suggestion::Category(category, count) => category_shown(*category, *count),
    }
}

/// A page of the Gestures window, as the Linux app's main, category and app pages.
pub fn page(request: &PageRequest) -> Result<Page, String> {
    let config = load()?;
    let gestures: Vec<Gesture> = config.gestures.iter().filter(|g| !g.is_deleted).cloned().collect();
    let options = catalog::options();
    if let Some(app) = &request.app {
        return Ok(app_page(app, &gestures, &options));
    }
    if let Some(category) = request.category {
        return Ok(category_page(category, &gestures, &options));
    }

    let query = request.query.trim();
    let searching = !query.is_empty();
    let visible: Vec<Shown> = gestures
        .iter()
        .map(|g| shown(g, &options))
        .filter(|g| catalog::search_matches(&g.name, query) || catalog::search_matches(&g.description, query))
        .collect();
    let categorized = catalog::find_suggestions(&options, &gestures, "").len() >= catalog::FEWEST_TO_CATEGORIZE;
    let shows_categories = !searching && categorized;
    let mut page = Page::default();
    let gestures_shown = !(shows_categories && (config.hide_gestures || visible.is_empty()));
    let none_shown = visible.is_empty();
    if gestures_shown && !visible.is_empty() {
        page.gestures = by_app(visible);
    }

    let found = catalog::find_suggestions(&options, &gestures, query);
    let gestures_in = catalog::gestures_by_category(&gestures, &options);
    let (apart, found) = catalog::arrange_suggestions(found, searching, None, &gestures_in);
    if !apart.is_empty() {
        page.options.push(OptionGroup {
            heading: Some("Create New Gesture".to_string()),
            options: apart.iter().map(|o| option_shown(o, &gestures, query)).collect(),
            apart: true,
        });
    }
    if !found.is_empty() {
        // The categories alone need no heading, as they're all the page has.
        let heading = (!shows_categories && apart.is_empty()).then(|| "Create New Gesture".to_string());
        page.options.push(OptionGroup {
            heading,
            options: found.iter().map(|s| suggestion_shown(s, &gestures, query)).collect(),
            apart: false,
        });
    }
    if none_shown && searching {
        page.no_match = Some(format!("No gestures match \u{201c}{query}\u{201d}."));
    }
    if gestures_shown && none_shown && page.options.is_empty() {
        page.empty = Some(if searching {
            ("Nothing Found".to_string(), Some("Try different words.".to_string()))
        } else {
            ("No Gestures".to_string(), None)
        });
    }
    Ok(page)
}

fn category_page(category: Category, gestures: &[Gesture], options: &[ActionOption]) -> Page {
    let mut page = Page { title: Some(category.name().to_string()), symbol: Some(category.symbol()), ..Page::default() };
    // The apps' gestures are each on its own app's page instead.
    if category != Category::Apps {
        let in_it: Vec<Shown> = gestures
            .iter()
            .filter(|g| catalog::gesture_category(g, options) == Some(category))
            .map(|g| shown(g, options))
            .collect();
        if !in_it.is_empty() {
            page.gestures.push(GestureGroup { heading: Some("Gestures".to_string()), gestures: in_it });
        }
    }
    let found = catalog::find_suggestions(options, gestures, "");
    let gestures_in = catalog::gestures_by_category(gestures, options);
    let (mut apart, mut found) = catalog::arrange_suggestions(found, false, Some(category), &gestures_in);
    // Every app, as each opens its own page. Those with gestures come first, apart from the rest.
    if category == Category::Apps {
        let mut apps: Vec<ActionOption> = options.iter().filter(|o| catalog::opened_app(&o.action).is_some()).cloned().collect();
        apps.sort_by_cached_key(|o| o.name.to_lowercase());
        let (with, without): (Vec<_>, Vec<_>) = apps
            .into_iter()
            .partition(|o| catalog::opened_app(&o.action).is_some_and(|app| gestures_for_app(gestures, app) > 0));
        apart = with;
        found = without.into_iter().map(Suggestion::Action).collect();
    }
    // The Apps page lists apps, which aren't gestures or actions, so it needs no heading.
    let headed = category != Category::Apps;
    if !apart.is_empty() {
        page.options.push(OptionGroup {
            heading: headed.then(|| "Create New Gesture".to_string()),
            options: apart.iter().map(|o| option_shown(o, gestures, "")).collect(),
            apart: true,
        });
    }
    if !found.is_empty() {
        page.options.push(OptionGroup {
            heading: (headed && apart.is_empty()).then(|| "Create New Gesture".to_string()),
            options: found.iter().map(|s| suggestion_shown(s, gestures, "")).collect(),
            apart: false,
        });
    }
    page
}

fn app_page(app: &str, gestures: &[Gesture], options: &[ActionOption]) -> Page {
    let name = catalog::app_name(app);
    let mut page = Page { title: Some(name.clone()), app: Some(app.to_string()), ..Page::default() };
    let (only_here, everywhere): (Vec<&Gesture>, Vec<&Gesture>) =
        gestures.iter().filter(|g| is_for_app(g, app)).partition(|g| !g.apps.is_empty());
    // Those for every app first, then those only for this one.
    if !everywhere.is_empty() {
        page.gestures.push(GestureGroup {
            heading: Some("Gestures".to_string()),
            gestures: everywhere.into_iter().map(|g| shown(g, options)).collect(),
        });
    }
    if !only_here.is_empty() {
        page.gestures.push(GestureGroup {
            heading: Some(format!("Gestures Inside {name}")),
            gestures: only_here.into_iter().map(|g| shown(g, options)).collect(),
        });
    }
    let opened = gestures.iter().any(|g| g.actions.first().and_then(catalog::opened_app) == Some(app));
    if !opened {
        if let Some(open) = options.iter().find(|o| catalog::opened_app(&o.action) == Some(app)) {
            let mut shown = option_shown(open, gestures, "");
            shown.name = format!("Open {name}");
            // It makes a gesture here, rather than leading to the app's page with its count.
            shown.count = 0;
            page.options.push(OptionGroup { heading: Some("Create New Gesture".to_string()), options: vec![shown], apart: false });
        }
    }
    let inside: Vec<OptionShown> = options
        .iter()
        .filter(|o| catalog::is_custom_shortcut(o) || catalog::is_advanced(o))
        .map(|o| OptionShown {
            name: format!("{} on {name}", o.name),
            apps: vec![app.to_string()],
            ..option_shown(o, gestures, "")
        })
        .collect();
    page.options.push(OptionGroup { heading: Some(format!("Create a New Gesture Inside {name}")), options: inside, apart: true });
    page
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

/// Whether an option is named by the user: a custom shortcut or an advanced action can't say
/// what they're for.
pub fn has_own_name(option: &ActionOption) -> bool {
    catalog::is_advanced(option) || catalog::is_custom_shortcut(option)
}

/// The name a gesture gets from its action, as the Linux app's `get_default_gesture_name`.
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
        _ => option.name.clone(),
    }
}

/// What a gesture still needs before it can be saved, if anything.
pub fn missing(edited: &Edited) -> Option<&'static str> {
    if edited.points.len() < 2 {
        return Some("Draw the gesture first");
    }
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

/// Where a gesture saved is kept, to show it there: its name, its category, and its app, whose
/// page an app's gesture is on.
#[derive(Debug, Clone, Serialize)]
pub struct Saved {
    pub name: String,
    pub category: Option<Category>,
    pub app: Option<String>,
}

fn saved_at(gesture: &Gesture, options: &[ActionOption]) -> Saved {
    let category = catalog::gesture_category(gesture, options);
    let app = (category == Some(Category::Apps))
        .then(|| match gesture.apps.as_slice() {
            [app] => Some(app.clone()),
            _ => gesture.actions.first().and_then(catalog::first_app).map(str::to_string),
        })
        .flatten();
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
        unique_name(&default_name(&option, &edited.detail), &config.gestures, own_id)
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

/// What the editor shows for an option: its name, whether it has a name of its own, and the name
/// a gesture made from it gets.
#[derive(Debug, Clone, Serialize)]
pub struct OptionInfo {
    pub name: String,
    pub own_name: bool,
    pub default_name: String,
    /// What there is to fill in: "keys", "command", "steps", or nothing.
    pub detail: Option<&'static str>,
    /// An app's own action can become an advanced action, to do more once the app is open.
    pub customizable: bool,
    pub works_here: bool,
    pub missing: Option<&'static str>,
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
        default_name: default_name(&option, &edited.detail),
        detail,
        customizable: catalog::opened_app(&option.action).is_some(),
        // What it will do once filled in, as one waiting for its keys or steps does nothing yet.
        works_here: action_for(&option, &edited.detail, edited.variables)
            .map_or(true, |action| catalog::works_here(&action)),
        missing: missing(edited),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn option(key: &str) -> ActionOption {
        find_option(key, &catalog::options()).unwrap()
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
}
