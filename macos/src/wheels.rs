//! What the window that changes an action wheel shows, as on Linux: what each of the wheel's eight
//! slots does, the actions a slot can have, and changing them.

use crate::action_wheels::{built_in_wheels, slot_label, Wheel, DIRECTION_NAMES};
use crate::catalog::{self, ActionOption, Category};
use crate::config::ActionType;
use serde::{Deserialize, Serialize};

/// A slot as the page shows it.
#[derive(Debug, Serialize)]
pub struct SlotShown {
    /// Its direction, like "Up Right".
    pub direction: &'static str,
    /// Its action as saved, or none while it's empty.
    pub action: Option<String>,
    pub label: String,
    pub symbol: &'static str,
    pub opens_wheel: bool,
    /// In one of Gestos's wheels, whether the user changed it, and what Gestos has there.
    pub changed: bool,
    pub default_label: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WheelShown {
    pub id: String,
    pub name: String,
    pub built_in: bool,
    /// Whether any slot of Gestos's wheel was changed.
    pub changed: bool,
    pub slots: Vec<SlotShown>,
    /// Its name where it isn't clear that it's a wheel.
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct Wheels {
    pub wheels: Vec<WheelShown>,
}

/// What an action is called on the page: as the gestures window names it, but shortcuts by what
/// they do.
fn name_of(action: &ActionType, options: &[ActionOption]) -> String {
    match (action, catalog::option_of(action, options)) {
        (ActionType::Keypress(_) | ActionType::OpenActionWheel(_), _) | (_, None) => slot_label(action),
        (_, Some(option)) => option.name,
    }
}

fn symbol_of(action: &ActionType, options: &[ActionOption]) -> &'static str {
    let category = catalog::option_of(action, options).map_or(Category::Other, |option| option.category);
    catalog::action_symbol(action, category)
}

fn wheel_shown(
    wheel: &Wheel,
    settings: &crate::action_wheels::WheelSettings,
    options: &[ActionOption],
) -> WheelShown {
    let original = built_in_wheels().into_iter().find(|built_in| wheel.built_in && built_in.id == wheel.id);
    let slots = wheel
        .slots
        .iter()
        .enumerate()
        .map(|(slot, action)| {
            let changed = wheel.built_in && settings.is_changed(&wheel.id, slot);
            let default_label = original.as_ref().filter(|_| changed).map(|original| {
                original.slots[slot].as_ref().map_or_else(|| "nothing".to_string(), |action| name_of(action, options))
            });
            SlotShown {
                direction: DIRECTION_NAMES[slot],
                action: action.as_ref().map(|action| action.to_string()),
                label: action.as_ref().map_or_else(|| "Empty".to_string(), |action| name_of(action, options)),
                symbol: action.as_ref().map_or("circle.dotted", |action| symbol_of(action, options)),
                opens_wheel: matches!(action, Some(ActionType::OpenActionWheel(_))),
                changed,
                default_label,
            }
        })
        .collect();
    WheelShown {
        id: wheel.id.clone(),
        name: wheel.name.clone(),
        built_in: wheel.built_in,
        changed: wheel.built_in && settings.wheel_is_changed(&wheel.id),
        slots,
        title: crate::action_wheels::wheel_title(&wheel.name),
    }
}

pub fn wheels() -> Result<Wheels, String> {
    let config = crate::editing::load()?;
    let options = catalog::options();
    let settings = &config.action_wheels;
    Ok(Wheels {
        wheels: settings
            .wheels()
            .iter()
            .map(|wheel| wheel_shown(wheel, settings, &options))
            .collect(),
    })
}

/// An action a slot can have, as the list of actions shows it.
#[derive(Debug, Serialize)]
pub struct ActionShown {
    pub action: String,
    pub name: String,
    pub symbol: &'static str,
}

#[derive(Debug, Serialize)]
pub struct ActionGroup {
    pub name: &'static str,
    /// The category's symbol, as the sidebar shows it.
    pub symbol: &'static str,
    /// Whether it's one the wheel's own actions are in, which the list starts with.
    pub own: bool,
    pub actions: Vec<ActionShown>,
}

/// Whether an action can go in a slot as it's listed: those that need keys, a command or a
/// folder chosen first can't, nor can ignoring a gesture.
fn fits_in_slot(option: &ActionOption) -> bool {
    !catalog::is_open_ended(option)
        && option.action != ActionType::Abort
        && option.action != ActionType::OpenFolder(String::new())
        && catalog::works_here(&option.action)
}

/// The categories of a wheel's actions, the one most of them are in first. Gestos's own wheel goes
/// by what Gestos put in it, whatever the user changed.
fn wheel_categories(wheel: &Wheel, options: &[ActionOption]) -> Vec<Category> {
    let original = built_in_wheels().into_iter().find(|built_in| wheel.built_in && built_in.id == wheel.id);
    let slots = original.as_ref().map_or(&wheel.slots, |original| &original.slots);
    let found: Vec<Category> = slots
        .iter()
        .flatten()
        .filter(|action| !matches!(action, ActionType::OpenActionWheel(_)))
        .filter_map(|action| catalog::option_of(action, options).map(|option| option.category))
        .collect();
    let count = |category: &Category| found.iter().filter(|c| *c == category).count();
    let mut ranked = found.clone();
    ranked.sort_by_key(|category| (std::cmp::Reverse(count(category)), *category));
    ranked.dedup();
    // Opening apps goes with the launchers, as both start an app.
    if let Some(place) = ranked.iter().position(|c| *c == Category::Launchers) {
        if !ranked.contains(&Category::Apps) {
            ranked.insert(place + 1, Category::Apps);
        }
    }
    ranked
}

/// The actions a slot of the wheel can have, by category: the wheel's own categories first, then
/// the others, and opening other wheels last.
pub fn actions(wheel_id: &str) -> Result<Vec<ActionGroup>, String> {
    let config = crate::editing::load()?;
    let wheel = config.action_wheels.find(wheel_id).ok_or("This wheel is gone")?;
    let options = catalog::options();
    let own = wheel_categories(&wheel, &options);
    let mut categories: Vec<Category> = options.iter().map(|option| option.category).collect();
    categories.sort();
    categories.dedup();
    categories.sort_by_key(|category| match own.iter().position(|c| c == category) {
        _ if *category == Category::Wheels => usize::MAX,
        Some(place) => place,
        None => usize::MAX - 1,
    });
    Ok(categories
        .into_iter()
        .map(|category| ActionGroup {
            name: category.name(),
            symbol: category.symbol(),
            own: own.contains(&category) || category == Category::Wheels,
            actions: options
                .iter()
                .filter(|option| option.category == category && fits_in_slot(option))
                .filter(|option| option.action != ActionType::OpenActionWheel(wheel_id.to_string()))
                .map(|option| ActionShown {
                    action: option.key(),
                    name: option.name.clone(),
                    symbol: catalog::action_symbol(&option.action, option.category),
                })
                .collect(),
        })
        .filter(|group| !group.actions.is_empty())
        .collect())
}

/// The actions a step of an advanced action can do, by category, as the wheels list theirs.
/// Shortcuts and apps are among them, and become steps of their own kind.
pub fn step_actions() -> Vec<ActionGroup> {
    let options = catalog::options();
    let mut categories: Vec<Category> = options.iter().map(|option| option.category).collect();
    categories.sort();
    categories.dedup();
    categories
        .into_iter()
        .map(|category| ActionGroup {
            name: category.name(),
            symbol: category.symbol(),
            own: false,
            actions: options
                .iter()
                .filter(|option| option.category == category && fits_in_slot(option))
                .filter(|option| crate::key_steps::step_for_action(&option.key()).is_some())
                .map(|option| ActionShown {
                    action: option.key(),
                    name: option.name.clone(),
                    symbol: catalog::action_symbol(&option.action, option.category),
                })
                .collect(),
        })
        .filter(|group| !group.actions.is_empty())
        .collect()
}

/// A change on the page.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// Puts an action in a slot, or empties it with none.
    Slot { wheel: String, slot: usize, action: Option<String> },
    RestoreSlot { wheel: String, slot: usize },
    RestoreWheel { wheel: String },
    Add,
    Rename { wheel: String, name: String },
    Remove { wheel: String },
}

/// Changes the wheels and saves them. Answers with the wheel to show then.
pub fn change(change: &Change) -> Result<String, String> {
    let mut config = crate::editing::load()?;
    let wheels = &mut config.action_wheels;
    let show = match change {
        Change::Slot { wheel, slot, action } => {
            let slot = (*slot).min(7);
            let action = match action {
                Some(text) => Some(ActionType::from_string(text).ok_or("That action can't be read")?),
                None => None,
            };
            wheels.set_slot(wheel, slot, action);
            wheel.clone()
        }
        Change::RestoreSlot { wheel, slot } => {
            wheels.restore_slot(wheel, (*slot).min(7));
            wheel.clone()
        }
        Change::RestoreWheel { wheel } => {
            wheels.restore_wheel(wheel);
            wheel.clone()
        }
        Change::Add => {
            let name = wheels.new_wheel_name();
            wheels.add_own(&name)
        }
        Change::Rename { wheel, name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err("A wheel needs a name".to_string());
            }
            wheels.rename_own(wheel, name);
            wheel.clone()
        }
        Change::Remove { wheel } => {
            wheels.remove_own(wheel);
            "window".to_string()
        }
    };
    config.save_to_file().map_err(|e| format!("Couldn't save the wheels: {e}"))?;
    Ok(show)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_read_from_the_window() {
        let change: Change =
            serde_json::from_str(r#"{"kind": "slot", "wheel": "window", "slot": 1, "action": "lock-screen"}"#).unwrap();
        assert!(matches!(change, Change::Slot { slot: 1, .. }));
        let change: Change = serde_json::from_str(r#"{"kind": "restore_wheel", "wheel": "media"}"#).unwrap();
        assert!(matches!(change, Change::RestoreWheel { .. }));
        let change: Change = serde_json::from_str(r#"{"kind": "add"}"#).unwrap();
        assert!(matches!(change, Change::Add));
    }
}
