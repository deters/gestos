//! What the windows for gestures share: an action's name, the option a gesture was made from, and
//! deleting a gesture, which can be undone.

use crate::actions::action_matches;
use crate::daemon::reload_daemon;
use crate::state::{AppState, EditorActionOption};
use crate::ui::main_window::{get_visible_gestures, refresh_gesture_list};
use gestos::config::{ActionType, Gesture};
use gestos::key_steps::{parse_steps, KeyStep};
use gtk::glib;
use gtk4 as gtk;
use std::cell::RefCell;
use std::rc::Rc;

/// Whether an option is the generic Custom Action, whose steps are filled in.
fn is_custom_action(option: &EditorActionOption) -> bool {
    matches!(&option.action_type, ActionType::Keyboard(steps) if steps.is_empty())
}

/// Whether a custom action's name is one made from the action, rather than one the user gave it.
/// Names from before the action was renamed count too.
pub fn is_automatic_name(name: &str, action_name: &str) -> bool {
    let name = name.trim();
    name.is_empty()
        || name.starts_with(action_name)
        || name.starts_with("Custom Action")
        || name.starts_with("Custom Keyboard Action")
}

/// A gesture name from what was searched for, with its first letter capitalized, unless the search
/// was for the action itself.
pub fn name_from_search(query: &str, action_name: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() || crate::suggestions::search_matches(action_name, query) {
        return None;
    }
    let mut letters = query.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

pub fn get_default_gesture_name(opt: &EditorActionOption, detail: &str) -> String {
    match &opt.action_type {
        ActionType::Keypress(keys) => {
            // A standard shortcut's keys are fixed, and say nothing its name doesn't.
            if detail.trim().is_empty() || detail.trim() == keys {
                opt.name.clone()
            } else {
                // Its keys as the standard shortcuts' names write them: Ctrl+Y.
                crate::actions::labelled_shortcut_name(&opt.name, detail.trim())
            }
        }
        // A single shortcut is named after its keys, as it always was. Longer actions would make
        // long names, so they keep the action's own.
        ActionType::Keyboard(_) => match parse_steps(detail).as_slice() {
            [KeyStep::Press(keys)] => format!("{} ({})", opt.name, keys),
            _ => opt.name.clone(),
        },
        ActionType::Execute(_) if opt.category == 7 => {
            if detail.trim().is_empty() {
                opt.name.clone()
            } else {
                format!("{} ({})", opt.name, gestos::config::short_command(detail))
            }
        }
        ActionType::Click(_) => {
            if detail.trim().is_empty() {
                opt.name.clone()
            } else {
                format!("{} ({})", opt.name, detail.trim())
            }
        }
        _ => opt.name.clone(),
    }
}
/// The action a gesture already has, as the editor describes actions. One no longer listed, like
/// a desktop shortcut that's gone, is still shown under the gesture's own name.
pub fn option_for_gesture(
    gesture: &Gesture,
    options: &[EditorActionOption],
) -> Option<EditorActionOption> {
    let action = gesture.actions.first()?;
    // A custom action whose app's own action is gone, as when the app was uninstalled, edits as a
    // custom action, where the app can be changed.
    let custom = || {
        options
            .iter()
            .find(|option| is_custom_action(option))
            .filter(|_| matches!(action, ActionType::Keyboard(_)))
            .cloned()
    };
    // A custom keyboard shortcut whose keys are a predefined one's stays custom, as it was made:
    // it goes by a name other than the predefined one's.
    let custom_shortcut = || {
        options.iter().find(|option| crate::suggestions::is_custom_shortcut(option)).cloned()
    };
    let found = options.iter().find(|option| action_matches(action, option)).cloned();
    let made_custom = matches!(
        (&found, action),
        (Some(option), ActionType::Keypress(_))
            if !crate::suggestions::is_custom_shortcut(option) && option.name != gesture.name
    );
    if made_custom {
        if let Some(option) = custom_shortcut() {
            return Some(option);
        }
    }
    // A template offered only on its apps' pages isn't among the options.
    let template = || match action {
        ActionType::Template(id) => crate::action_templates::find(id).map(|t| crate::action_templates::option(&t)),
        _ => None,
    };
    found
        .or_else(template)
        .or_else(custom)
        .or_else(|| {
            Some(EditorActionOption {
                // The category for Run Command, the one kind whose details depend on it.
                category: 7,
                action_type: action.clone(),
                name: gesture.name.clone(),
                tooltip: String::new(),
            })
        })
}

/// A name no other gesture has, adding a number if needed: "Close Window (2)".
pub fn unique_gesture_name(name: &str, gestures: &[Gesture], own_id: Option<&str>) -> String {
    let is_taken = |candidate: &str| {
        gestures
            .iter()
            .any(|gesture| gesture.name == candidate && Some(gesture.id.as_str()) != own_id)
    };
    if !is_taken(name) {
        return name.to_string();
    }
    (2..)
        .map(|number| format!("{name} ({number})"))
        .find(|candidate| !is_taken(candidate))
        .unwrap()
}

/// Whether an option is "Run Command in Shell" or "Advanced Action", whose command or steps the
/// user writes.
pub fn opens_in_editor(option: &EditorActionOption) -> bool {
    is_custom_action(option)
        || (matches!(option.action_type, ActionType::Execute(_)) && option.category == 7)
}

/// A gesture's points as the configuration writes them.
pub fn raw_movement(points: &[gestos::protractor::Point2D]) -> String {
    points.iter().map(|p| format!("{},{}", p.x as i32, p.y as i32)).collect::<Vec<_>>().join(" ")
}

/// Deletes a gesture right away, with a toast to bring it back. The focus moves to the gesture
/// after it in the list, or before it at the end. The toast is returned, to take it back.
pub fn delete_gesture(state_rc: &Rc<RefCell<AppState>>, id: &str) -> Option<adw::Toast> {
    let mut state = state_rc.borrow_mut();
    let pos = state.config.gestures.iter().position(|g| g.id == id)?;
    let visible = get_visible_gestures(&state, state.open_category);
    let next = visible.iter().position(|g| g.id == id).and_then(|i| {
        visible.get(i + 1).or_else(|| i.checked_sub(1).and_then(|i| visible.get(i)))
    });
    let next_name = next.map(|g| g.name.clone());
    let removed = state.config.gestures.remove(pos);
    if let Err(e) = state.config.save_to_file() {
        println!("Failed to save config to file on delete: {}", e);
    }
    println!("Gesture deleted successfully: {}", removed.name);
    reload_daemon(state.dbus_conn.as_ref(), Some(&crate::ui::main_window::dialog_parent(&state)));

    let toast = adw::Toast::new(&format!(
        "\u{201c}{}\u{201d} deleted",
        glib::markup_escape_text(&removed.name)
    ));
    toast.set_button_label(Some("_Undo"));
    let state_undo = Rc::downgrade(state_rc);
    toast.connect_button_clicked(move |_| {
        if let Some(state_rc) = state_undo.upgrade() {
            restore_gesture(&state_rc, &removed, pos);
        }
    });
    state.toasts.add_toast(toast.clone());
    drop(state);
    refresh_gesture_list(state_rc, next_name.as_deref());
    Some(toast)
}

/// Puts a deleted gesture back where it was. Its name may have been taken since, and then it gets
/// a number, as a new gesture would.
fn restore_gesture(state_rc: &Rc<RefCell<AppState>>, removed: &Gesture, pos: usize) {
    let mut state = state_rc.borrow_mut();
    if state.config.gestures.iter().any(|g| g.id == removed.id) {
        return;
    }
    let mut gesture = removed.clone();
    gesture.name = unique_gesture_name(&gesture.name, &state.config.gestures, None);
    let name = gesture.name.clone();
    let pos = pos.min(state.config.gestures.len());
    state.config.gestures.insert(pos, gesture);
    if let Err(e) = state.config.save_to_file() {
        println!("Failed to save config to file on undo: {}", e);
    }
    reload_daemon(state.dbus_conn.as_ref(), Some(&crate::ui::main_window::dialog_parent(&state)));
    drop(state);
    refresh_gesture_list(state_rc, Some(&name));
}

/// Whether a gesture presses a shortcut the user recorded, whose keys can be changed, rather than
/// one Gestos or an app offers.
pub fn is_own_shortcut(gesture: &Gesture) -> bool {
    let Some(ActionType::Keypress(keys)) = gesture.actions.first() else { return false };
    let offered_by_app = || match gesture.apps.as_slice() {
        [app] => gestos::app_shortcuts::title_for(app, keys).is_some(),
        _ => false,
    };
    crate::actions::standard_shortcut_name(keys).as_deref() != Some(gesture.name.as_str()) && !offered_by_app()
}

/// Whether a shortcut's name was made from its keys, rather than given by the user.
pub fn is_automatic_shortcut_name(name: &str) -> bool {
    ["Custom Keyboard Shortcut", "Keyboard Shortcut", "Custom Keyboard Action"].iter().any(|made| name.starts_with(made))
}

/// What to say about keys being recorded that something else has already: another gesture, or a
/// standard shortcut. They can be used all the same.
fn shortcut_in_use(gestures: &[Gesture], keys: &str, own_id: Option<&str>) -> Option<String> {
    let other = gestures.iter().find(|gesture| {
        !gesture.is_deleted
            && Some(gesture.id.as_str()) != own_id
            && matches!(gesture.actions.first(), Some(ActionType::Keypress(its)) if gestos::app_shortcuts::same_keys(its, keys))
    });
    other
        .map(|gesture| gesture.name.clone())
        .or_else(|| crate::actions::standard_shortcut_name(keys))
        .map(|name| format!("\u{201c}{name}\u{201d} already uses this shortcut"))
}

pub fn shortcut_notice(state_rc: &Rc<RefCell<AppState>>, own_id: Option<String>) -> Rc<dyn Fn(&str) -> Option<String>> {
    let state_weak = Rc::downgrade(state_rc);
    Rc::new(move |keys| {
        let state_rc = state_weak.upgrade()?;
        let state = state_rc.borrow();
        shortcut_in_use(&state.config.gestures, keys, own_id.as_deref())
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_custom_actions_own_name_is_kept() {
        let action = "Advanced Action";
        assert!(is_automatic_name("Advanced Action", action));
        assert!(is_automatic_name("Advanced Action (Control+T)", action));
        assert!(is_automatic_name("Custom Action (Control+T)", action));
        assert!(is_automatic_name("Custom Keyboard Action (Alt+F4)", action));
        assert!(is_automatic_name("  ", action));
        assert!(!is_automatic_name("New tab", action));
    }

    #[test]
    fn a_new_custom_action_is_named_after_the_search() {
        let action = "Advanced Action";
        assert_eq!(name_from_search("  new tab ", action).as_deref(), Some("New tab"));
        assert_eq!(name_from_search("advanced", action), None);
        assert_eq!(name_from_search("advanced act", action), None);
        assert_eq!(name_from_search("", action), None);
    }
    use super::*;
    use gestos::modifiers::Modifiers;

    fn gesture(id: &str, name: &str) -> Gesture {
        Gesture {
            id: id.to_string(),
            name: name.to_string(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: Vec::new(),
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Modifiers::default(),
            apps: Vec::new(),
        }
    }

    fn option(category: usize, action_type: ActionType, name: &str) -> EditorActionOption {
        EditorActionOption {
            category,
            action_type,
            name: name.to_string(),
            tooltip: String::new(),
        }
    }

    #[test]
    fn a_gesture_finds_its_action_in_the_list() {
        let mut close = gesture("a", "My name");
        close.actions = vec![ActionType::Gnome("close".to_string())];
        let options = [option(6, ActionType::Gnome("close".to_string()), "Close window")];
        assert_eq!(option_for_gesture(&close, &options).unwrap().name, "Close window");
    }

    #[test]
    fn an_unlisted_action_is_still_shown_under_the_gesture_name() {
        let mut gone = gesture("a", "My name");
        gone.actions = vec![ActionType::Gnome("gone".to_string())];
        let found = option_for_gesture(&gone, &[]).unwrap();
        assert_eq!(found.name, "My name");
        assert_eq!(found.action_type, gone.actions[0]);
        assert!(!opens_in_editor(&found));

        let mut command = gesture("b", "Editor");
        command.actions = vec![ActionType::Execute("gedit".into())];
        assert!(opens_in_editor(&option_for_gesture(&command, &[]).unwrap()));
    }

    #[test]
    fn a_custom_shortcut_with_predefined_keys_stays_custom() {
        let options = crate::actions::get_static_action_options();
        let mut undo = gesture("a", "Undo (Ctrl+Z)");
        undo.actions = vec![ActionType::Keypress("Control+Z".to_string())];
        assert_eq!(option_for_gesture(&undo, &options).unwrap().name, "Undo (Ctrl+Z)");
        let mut own = gesture("b", "Take it back");
        own.actions = undo.actions.clone();
        assert_eq!(option_for_gesture(&own, &options).unwrap().name, "Custom Keyboard Shortcut");
    }

    #[test]
    fn a_gesture_without_actions_has_nothing_to_show() {
        assert!(option_for_gesture(&gesture("a", "Empty"), &[]).is_none());
    }

    #[test]
    fn a_free_name_is_kept() {
        let gestures = [gesture("a", "Back")];
        assert_eq!(unique_gesture_name("Close", &gestures, None), "Close");
    }

    #[test]
    fn a_taken_name_gets_the_first_free_number() {
        let gestures = [gesture("a", "Close"), gesture("b", "Close (2)")];
        assert_eq!(unique_gesture_name("Close", &gestures, None), "Close (3)");
    }

    #[test]
    fn only_run_command_and_advanced_action_open_in_editor() {
        assert!(opens_in_editor(&option(7, ActionType::Execute(Default::default()), "Run Command in Shell")));
        assert!(opens_in_editor(&option(0, ActionType::Keyboard(Vec::new()), "Advanced Action")));
        assert!(!opens_in_editor(&option(0, ActionType::Keypress(String::new()), "Custom Keyboard Shortcut")));
        assert!(!opens_in_editor(&option(0, ActionType::Keypress("Control+C".into()), "Copy")));
        assert!(!opens_in_editor(&option(0, ActionType::Click(None), "Click")));
        assert!(!opens_in_editor(&option(
            0,
            ActionType::Keyboard(vec![KeyStep::Open("firefox.desktop".into())]),
            "Open Firefox",
        )));
        assert!(!opens_in_editor(&option(1, ActionType::Kill, "Close Window")));
    }

    #[test]
    fn a_gesture_may_keep_its_own_name() {
        let gestures = [gesture("a", "Close"), gesture("b", "Back")];
        assert_eq!(unique_gesture_name("Close", &gestures, Some("a")), "Close");
        assert_eq!(unique_gesture_name("Back", &gestures, Some("a")), "Back (2)");
    }

    fn pressing(id: &str, name: &str, keys: &str) -> Gesture {
        Gesture {
            id: id.to_string(),
            name: name.to_string(),
            raw_movement: String::new(),
            points: Vec::new(),
            actions: vec![ActionType::Keypress(keys.to_string())],
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Default::default(),
            apps: Vec::new(),
        }
    }

    #[test]
    fn only_recorded_shortcuts_can_change_their_keys() {
        let copy = crate::actions::standard_shortcut_name("Control+C").unwrap();
        assert!(!is_own_shortcut(&pressing("1", &copy, "Control+C")));
        assert!(is_own_shortcut(&pressing("2", "My Copy", "Control+C")));
        assert!(is_own_shortcut(&pressing("3", "Custom Keyboard Shortcut (Ctrl+Alt+K)", "Control+Alt+K")));
        assert!(is_automatic_shortcut_name("Custom Keyboard Shortcut (Ctrl+Alt+K)"));
        assert!(!is_automatic_shortcut_name("My Copy"));
    }

    #[test]
    fn a_shortcut_in_use_is_named() {
        let gestures = [pressing("1", "Paste Special", "Control+Alt+V")];
        let used = shortcut_in_use(&gestures, "Alt+Control+V", None);
        assert_eq!(used.as_deref(), Some("\u{201c}Paste Special\u{201d} already uses this shortcut"));
        // Its own keys aren't another's.
        assert_eq!(shortcut_in_use(&gestures, "Control+Alt+V", Some("1")), None);
        assert!(shortcut_in_use(&gestures, "Control+C", None).unwrap().contains("Copy"));
        assert_eq!(shortcut_in_use(&gestures, "Control+Alt+Shift+K", None), None);
    }
}
