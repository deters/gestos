//! The shortcuts, commands and advanced actions the user made, which are kept whether they have a
//! gesture or not, as on macOS. One with a gesture shows on its gesture's row, and is offered again
//! if the gesture is cleared.

use crate::state::EditorActionOption;
use crate::suggestions::{is_custom_shortcut, same_action};
use gestos::config::{ActionType, Gesture, OwnAction};

/// What an action the user made does, if it can be read.
pub fn action_of(own: &OwnAction) -> Option<ActionType> {
    ActionType::from_string(&own.action)
}

/// Whether two lists of apps are the same, in any order.
pub fn same_apps(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|app| b.contains(app))
}

/// Whether a gesture runs an action the user made, in the same apps.
fn is_gesture_of(gesture: &Gesture, own: &OwnAction) -> bool {
    !gesture.is_deleted
        && same_apps(&own.apps, &gesture.apps)
        && gesture.actions.first().zip(action_of(own)).is_some_and(|(its, action)| same_action(its, &action))
}

/// The user's own actions that have no gesture, whose rows offer to set one.
pub fn without_gesture<'a>(own: &'a [OwnAction], gestures: &'a [Gesture]) -> impl Iterator<Item = &'a OwnAction> {
    own.iter().filter(move |own| !gestures.iter().any(|gesture| is_gesture_of(gesture, own)))
}

/// Whether an option makes an action of one's own: a shortcut, a command or an advanced action.
pub fn makes_own(option: &EditorActionOption) -> bool {
    is_custom_shortcut(option)
        || match &option.action_type {
            ActionType::Keyboard(steps) => steps.is_empty(),
            ActionType::Execute(command) => command.is_empty(),
            _ => false,
        }
}

/// Whether an action the user made was made with an option.
pub fn is_made_with(action: &ActionType, option: &EditorActionOption) -> bool {
    makes_own(option)
        && matches!(
            (action, &option.action_type),
            (ActionType::Keypress(_), ActionType::Keypress(_))
                | (ActionType::Execute(_), ActionType::Execute(_))
                | (ActionType::Keyboard(_), ActionType::Keyboard(_))
        )
}

/// Whether two of the user's actions are the same one, for the same apps.
fn is_same(a: &OwnAction, b: &OwnAction) -> bool {
    let actions = action_of(a).zip(action_of(b));
    same_apps(&a.apps, &b.apps) && (a.action == b.action || actions.is_some_and(|(a, b)| same_action(&a, &b)))
}

pub fn contains(all: &[OwnAction], own: &OwnAction) -> bool {
    all.iter().any(|its| is_same(its, own))
}

/// Puts an action in another's place, or last, and never the same one twice for the same apps.
/// Without a new one, the old one is removed.
pub fn replace(all: &mut Vec<OwnAction>, old: Option<&OwnAction>, new: Option<OwnAction>) {
    let mut place = all.len();
    if let Some(index) = old.and_then(|old| all.iter().position(|its| is_same(its, old))) {
        all.remove(index);
        place = index;
    }
    let Some(new) = new else { return };
    match all.iter_mut().find(|its| is_same(its, &new)) {
        Some(its) if !new.name.is_empty() => *its = new,
        Some(its) => its.action = new.action,
        None => all.insert(place, new),
    }
}

/// What the row of an action the user made calls it, as its gesture's row would: its name, with a
/// shortcut's keys after it.
pub fn title(own: &OwnAction) -> String {
    let Some(action) = action_of(own) else { return own.name.clone() };
    let in_app = || match (&action, own.apps.as_slice()) {
        (ActionType::Keypress(keys), [app]) => gestos::app_shortcuts::title_for(app, keys),
        _ => None,
    };
    let name = Some(own.name.clone()).filter(|name| !name.is_empty()).or_else(in_app);
    match (name, &action) {
        (Some(name), ActionType::Keypress(keys)) => crate::actions::labelled_shortcut_name(&name, keys),
        (Some(name), _) => name,
        (None, action) => crate::ui::components::get_action_human_readable(action),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(action: &str, name: &str) -> OwnAction {
        OwnAction { action: action.into(), name: name.into(), apps: Vec::new() }
    }

    #[test]
    fn an_action_changes_in_its_place_and_is_never_there_twice() {
        let mut all = vec![own("keypress Control+K", "One"), own("exec echo a", "Two")];
        replace(&mut all, Some(&own("keypress Control+K", "One")), Some(own("keypress Control+J", "One")));
        assert_eq!(all[0].action, "keypress Control+J");
        // Made again without a name, it keeps the one it has.
        replace(&mut all, None, Some(own("exec echo a", "")));
        assert_eq!((all.len(), all[1].name.as_str()), (2, "Two"));
        replace(&mut all, Some(&own("exec echo a", "")), None);
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn one_with_a_gesture_in_the_same_apps_isnt_offered() {
        let all = [own("keypress Control+K", "One"), own("keypress Control+J", "Two")];
        let gesture = Gesture {
            id: "1".into(),
            name: "One".into(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: vec![ActionType::Keypress("Control+K".into())],
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Default::default(),
            apps: Vec::new(),
        };
        let mut in_app = gesture.clone();
        in_app.apps = vec!["org.x.App".into()];
        assert_eq!(without_gesture(&all, &[gesture]).count(), 1);
        assert_eq!(without_gesture(&all, &[in_app]).count(), 2);
    }

    #[test]
    fn a_named_shortcut_is_shown_with_its_keys() {
        assert_eq!(title(&own("keypress Control+K", "New Note")), "New Note (Ctrl+K)");
        assert_eq!(title(&own("exec echo a", "Say It")), "Say It");
    }
}
