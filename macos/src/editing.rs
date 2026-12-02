//! Listing, saving and deleting gestures for the Gestures window, in `gestos.yaml`, the same way
//! the Linux app does.

use crate::catalog;
use crate::config::{ActionType, Configuration, Gesture};
use crate::modifiers::Modifiers;
use crate::protractor::{confused_with, simplify_points, Point2D};
use serde::{Deserialize, Serialize};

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

/// A gesture as the window shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub id: String,
    pub name: String,
    pub points: Vec<[f64; 2]>,
    pub action: String,
    pub action_name: String,
    pub category: &'static str,
    pub symbol: &'static str,
    pub works_here: bool,
    pub held: Held,
    pub apps: Vec<String>,
}

/// A gesture as the editor gives it back. Without an ID, it's a new one.
#[derive(Debug, Clone, Deserialize)]
pub struct Edited {
    pub id: Option<String>,
    pub name: String,
    pub points: Vec<[f64; 2]>,
    pub action: String,
    #[serde(default)]
    pub held: Held,
    #[serde(default)]
    pub apps: Vec<String>,
}

fn load() -> Result<Configuration, String> {
    crate::gestures::make_starter_file();
    Configuration::load_trusted(crate::gestures::path())
}

fn shown(gesture: &Gesture) -> Shown {
    let (entry, works_here) = match gesture.actions.first() {
        Some(action) => catalog::describe(action),
        None => catalog::describe(&ActionType::Abort),
    };
    Shown {
        id: gesture.id.clone(),
        name: gesture.name.clone(),
        points: gesture.points.iter().map(|p| [p.x, p.y]).collect(),
        action: entry.action,
        action_name: entry.name,
        category: entry.category,
        symbol: entry.symbol,
        works_here,
        held: gesture.modifiers.into(),
        apps: gesture.apps.clone(),
    }
}

pub fn list() -> Result<Vec<Shown>, String> {
    let config = load()?;
    Ok(config.gestures.iter().filter(|g| !g.is_deleted).map(shown).collect())
}

fn points_of(points: &[[f64; 2]]) -> Vec<Point2D> {
    points.iter().map(|[x, y]| Point2D { x: *x, y: *y }).collect()
}

/// The path as saved, in whole points, like the Linux app saves it.
fn movement(points: &[Point2D]) -> String {
    simplify_points(points, SIMPLIFY_EPSILON)
        .iter()
        .map(|p| format!("{},{}", p.x.round() as i64, p.y.round() as i64))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Saves a gesture, new or changed, and gives back its ID.
pub fn save(edited: &Edited) -> Result<String, String> {
    let name = edited.name.trim().to_string();
    if name.is_empty() {
        return Err("Give the gesture a name.".to_string());
    }
    let points = points_of(&edited.points);
    if points.len() < 2 {
        return Err("Draw the gesture first.".to_string());
    }
    let action = ActionType::from_string(&edited.action).ok_or_else(|| "Choose what the gesture does.".to_string())?;
    if let ActionType::Keypress(keys) = &action {
        crate::keycodes::parse_combo(keys).map_err(|e| format!("The shortcut can't be pressed: {e}."))?;
    }
    if let ActionType::Execute(command) = &action {
        if command.text.trim().is_empty() {
            return Err("Type the command to run.".to_string());
        }
    }

    let mut config = load()?;
    let others = config.gestures.iter().filter(|g| Some(&g.id) != edited.id.as_ref());
    if others.clone().any(|g| g.name.eq_ignore_ascii_case(&name)) {
        return Err(format!("Another gesture is called \"{name}\"."));
    }
    let raw_movement = movement(&points);
    let parsed = crate::config::parse_points(&raw_movement);
    let apps: Vec<String> = edited.apps.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
    let modifiers: Modifiers = edited.held.into();

    let id = match edited.id.as_ref().and_then(|id| config.gestures.iter_mut().find(|g| &g.id == id)) {
        Some(gesture) => {
            gesture.name = name;
            gesture.raw_movement = raw_movement;
            gesture.points = parsed;
            gesture.actions = vec![action];
            gesture.modifiers = modifiers;
            gesture.apps = apps;
            gesture.is_modified = true;
            gesture.id.clone()
        }
        None => {
            let id = crate::config::generate_unique_id();
            config.gestures.push(Gesture {
                id: id.clone(),
                name,
                raw_movement,
                points: parsed,
                actions: vec![action],
                is_custom: true,
                is_modified: false,
                is_deleted: false,
                modifiers,
                apps,
            });
            id
        }
    };
    config.save_to_file().map_err(|e| format!("Couldn't save the gestures: {e}"))?;
    Ok(id)
}

pub fn delete(id: &str) -> Result<(), String> {
    let mut config = load()?;
    let before = config.gestures.len();
    config.gestures.retain(|g| g.id != id);
    if config.gestures.len() == before {
        return Ok(());
    }
    config.save_to_file().map_err(|e| format!("Couldn't save the gestures: {e}"))
}

/// The gesture a drawing would be taken for, other than the one being edited, among those held
/// with the same keys. Drawing it would then run one of the two.
pub fn similar(points: &[[f64; 2]], except: Option<&str>, held: Held) -> Option<String> {
    let config = load().ok()?;
    let modifiers: Modifiers = held.into();
    let templates: Vec<(String, Vec<Point2D>)> = config
        .gestures
        .iter()
        .filter(|g| !g.is_deleted && Some(g.id.as_str()) != except && g.modifiers == modifiers)
        .map(|g| (g.name.clone(), g.points.clone()))
        .collect();
    confused_with(&points_of(points), &templates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_drawings_in_whole_points_without_needless_ones() {
        let line: Vec<Point2D> = (0..=50).map(|i| Point2D { x: i as f64 * 2.0, y: 0.3 }).collect();
        assert_eq!(movement(&line), "0,0 100,0");
        let corner = [Point2D { x: 0.0, y: 0.0 }, Point2D { x: 0.0, y: 50.4 }, Point2D { x: 0.0, y: 100.0 }, Point2D { x: 100.0, y: 100.0 }];
        assert_eq!(movement(&corner), "0,0 0,100 100,100");
    }

    #[test]
    fn keys_held_go_both_ways() {
        let held = Held { control: true, option: false, shift: true, command: true };
        let modifiers: Modifiers = held.into();
        assert_eq!(Held::from(modifiers), held);
    }
}
