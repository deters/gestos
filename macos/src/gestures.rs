//! The user's gestures, from the same `gestos.yaml` as on Linux, and finding the one drawn.

use crate::action_wheels::SwipeTimeout;
use crate::config::{Configuration, Gesture};
use crate::modifiers::Modifiers;
use crate::protractor::{match_gesture_candidates, Point2D};
use std::path::PathBuf;
use std::time::SystemTime;

/// The button that draws when none is chosen: the right one, numbered as on Linux.
pub const DEFAULT_BUTTON: i32 = 3;

/// The buttons that can draw, as Linux names and numbers them.
pub const DRAW_BUTTONS: [(&str, i32); 4] = [("Right", 3), ("Middle", 2), ("Back", 8), ("Forward", 9)];

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GestureOptions {
    pub show_path: bool,
    pub draw_button: i32,
    pub overview_click: bool,
    /// Whether the window under the pointer where a gesture starts becomes active before its
    /// action runs: "Target App" in Settings.
    #[serde(default)]
    pub act_on_window_under_pointer: bool,
    /// Whether going past an action wheel's edge runs the action there, without a click:
    /// "Selection Mode" in Settings.
    #[serde(default)]
    pub wheels_swipe: bool,
    /// How long an action wheel stays open with Swipe.
    #[serde(default)]
    pub wheels_swipe_timeout: SwipeTimeout,
}

pub fn path() -> PathBuf {
    crate::config::get_default_config_path()
}

/// Makes the gestures file, with no gestures, unless there's a file already, which is the user's.
pub fn make_file_if_missing() {
    if let Err(e) = crate::config::initialize_user_config_if_missing() {
        eprintln!("gestos: Couldn't make {}: {e}", path().display());
    }
}

pub struct Gestures {
    config: Option<Configuration>,
    modified: Option<SystemTime>,
}

impl Gestures {
    pub fn new() -> Self {
        Gestures { config: None, modified: None }
    }

    /// Reads the file again when it's changed since it was read.
    /// Reads the file again when it's changed since it was read, and has the mouse draw as it
    /// says.
    pub fn load(&mut self) {
        let path = path();
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.config.is_some() && modified == self.modified {
            return;
        }
        self.modified = modified;
        match Configuration::load_trusted(&path) {
            Ok(config) => {
                println!("gestos: Read {} gestures from {}.", config.gestures.len(), path.display());
                crate::mouse::set_options(config.button.unwrap_or(DEFAULT_BUTTON), config.overview_click);
                crate::mouse::set_key_slider(config.key_slider, config.key_slider_keys());
                self.config = Some(config);
            }
            Err(problem) => {
                eprintln!("gestos: Couldn't read the gestures: {problem}");
                crate::mouse::set_key_slider(None, None);
                self.config = None;
            }
        }
    }

    /// Whether the path is drawn as it's drawn.
    pub fn show_path(&mut self) -> bool {
        self.options().show_path
    }

    /// The settings kept in the gestures' file, as Linux keeps them there.
    pub fn options(&mut self) -> GestureOptions {
        self.load();
        match &self.config {
            Some(config) => GestureOptions {
                show_path: config.show_path,
                draw_button: config.button.unwrap_or(DEFAULT_BUTTON),
                overview_click: config.overview_click,
                act_on_window_under_pointer: config.act_on_window_under_pointer,
                wheels_swipe: config.action_wheels.swipe,
                wheels_swipe_timeout: config.action_wheels.swipe_timeout,
            },
            None => GestureOptions {
                show_path: true,
                draw_button: DEFAULT_BUTTON,
                overview_click: false,
                act_on_window_under_pointer: false,
                wheels_swipe: false,
                wheels_swipe_timeout: SwipeTimeout::default(),
            },
        }
    }

    /// Saves the settings kept in the gestures' file, when they've changed.
    pub fn set_options(&mut self, options: &GestureOptions) -> Result<(), String> {
        self.load();
        let config = self.config.as_mut().ok_or("The gestures' file can't be read, so the settings can't be saved in it")?;
        let button = (options.draw_button != DEFAULT_BUTTON).then_some(options.draw_button);
        if config.show_path == options.show_path
            && config.button == button
            && config.overview_click == options.overview_click
            && config.act_on_window_under_pointer == options.act_on_window_under_pointer
            && config.action_wheels.swipe == options.wheels_swipe
            && config.action_wheels.swipe_timeout == options.wheels_swipe_timeout
        {
            return Ok(());
        }
        config.show_path = options.show_path;
        config.button = button;
        config.overview_click = options.overview_click;
        config.act_on_window_under_pointer = options.act_on_window_under_pointer;
        config.action_wheels.swipe = options.wheels_swipe;
        config.action_wheels.swipe_timeout = options.wheels_swipe_timeout;
        config.save_to_file().map_err(|e| format!("Couldn't save the gestures' file: {e}"))?;
        crate::mouse::set_options(options.draw_button, options.overview_click);
        self.modified = std::fs::metadata(path()).and_then(|m| m.modified()).ok();
        Ok(())
    }

    /// Whether gestures are disabled in an app, while it's in front.
    pub fn is_paused(&mut self, app: Option<&str>) -> bool {
        self.load();
        let (Some(config), Some(app)) = (self.config.as_ref(), app) else { return false };
        config.gestures_paused.iter().any(|paused| paused == app)
    }

    /// The gestures a drawing is close to, with the modifiers held, in the app in front, the
    /// closest first. Those made for that app are an exception to those that work everywhere, so
    /// when a drawing matches both, only the app's own count, as on Linux. Several are offered to
    /// choose from.
    pub fn candidates(&mut self, points: &[Point2D], modifiers: Modifiers, app: Option<&str>) -> Vec<Gesture> {
        self.load();
        let Some(config) = self.config.as_ref() else { return Vec::new() };
        let templates: Vec<(String, Vec<Point2D>)> = config
            .gestures
            .iter()
            .filter(|g| !g.is_deleted && g.modifiers == modifiers && g.works_in(app))
            .map(|g| (g.name.clone(), g.points.clone()))
            .collect();
        let candidates: Vec<Gesture> = match_gesture_candidates(points, &templates)
            .iter()
            .filter_map(|name| config.gestures.iter().find(|g| &g.name == name).cloned())
            .collect();
        if candidates.iter().any(|g| !g.apps.is_empty()) {
            candidates.into_iter().filter(|g| !g.apps.is_empty()).collect()
        } else {
            candidates
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gestures with paths that must not be taken for each other.
    const SAMPLE_GESTURES: &str = r#"global:
  Next Space:
    move: "0,0 100,0"
    do: workspace-right
  Previous Space:
    move: "100,0 0,0"
    do: workspace-left
  Mission Control:
    move: "0,100 0,0"
    do: show-overview
  Minimize:
    move: "0,0 0,100"
    do: iconify
  Close Window:
    move: "0,0 0,100 100,100"
    do: kill
  Full Screen:
    move: "0,0 100,0 100,100"
    do: toggle-fullscreen
  Tile Windows:
    move: "0,100 0,0 100,0"
    do: toggle-tile-windows
  New Tab:
    move: "0,100 50,0 100,100"
    do: keypress Super+T
  Terminal:
    move: "0,0 0,100 100,100 100,0"
    do: terminal
"#;

    /// A gestures file with this text, read from a folder of the test's own, as tests run at the
    /// same time.
    fn read(test: &str, text: &str) -> Configuration {
        let dir = std::env::temp_dir().join(format!("gestos-gestures-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gestos.yaml");
        std::fs::write(&file, text).unwrap();
        let config = Configuration::load_trusted(&file).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        config
    }

    #[test]
    fn a_new_gestures_file_has_no_gestures() {
        let config = read("new", &crate::config::empty_config_text());
        assert!(config.gestures.is_empty());
    }

    #[test]
    fn tells_gestures_apart() {
        let config = read("apart", SAMPLE_GESTURES);
        assert_eq!(config.gestures.len(), 9);
        let templates: Vec<(String, Vec<Point2D>)> =
            config.gestures.iter().map(|g| (g.name.clone(), g.points.clone())).collect();
        for gesture in &config.gestures {
            // Drawn bigger and a little off, as a hand would.
            let drawn: Vec<Point2D> = gesture
                .points
                .iter()
                .enumerate()
                .map(|(i, p)| Point2D { x: p.x * 3.0 + 40.0 + (i % 2) as f64 * 4.0, y: p.y * 3.0 + 70.0 })
                .collect();
            let drawn = interpolate(&drawn);
            let matched = match_gesture_candidates(&drawn, &templates);
            assert_eq!(matched.first(), Some(&gesture.name), "{} matched {matched:?}", gesture.name);
        }
    }

    /// Points every few pixels along a path, as a mouse gives them.
    fn interpolate(corners: &[Point2D]) -> Vec<Point2D> {
        let mut points = vec![corners[0]];
        for pair in corners.windows(2) {
            for step in 1..=20 {
                let t = step as f64 / 20.0;
                points.push(Point2D { x: pair[0].x + (pair[1].x - pair[0].x) * t, y: pair[0].y + (pair[1].y - pair[0].y) * t });
            }
        }
        points
    }
}
