import os

def slice_file(lines, ranges):
    out = []
    for (start, end) in ranges:
        out.extend(lines[start-1:end])
    return "".join(out)

with open("src/bin/gestos.rs", "r") as f:
    lines = f.readlines()

os.makedirs("src/bin/gestos/ui", exist_ok=True)

state_rs = """use mygestures::config::{ActionType, Configuration, Gesture};
use std::cell::RefCell;
use std::rc::Rc;

""" + slice_file(lines, [(11, 31), (455, 465)])

actions_rs = """use crate::state::*;
use mygestures::config::ActionType;
use std::process::Command;

""" + slice_file(lines, [(32, 453)])

daemon_rs = """use gtk::prelude::*;
use std::process::Command;
use crate::ui::components::show_error_dialog;
use gtk4 as gtk;

""" + slice_file(lines, [(467, 488), (545, 675)])

system_rs = """use std::path::PathBuf;

""" + slice_file(lines, [(677, 778)])

ui_components_rs = """use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;
use mygestures::config::{ActionType, Gesture};
use crate::state::{AppState, EditorActionOption};

""" + slice_file(lines, [(490, 543), (780, 807), (809, 926), (928, 998), (1000, 1147), (2244, 2299)])

ui_shortcut_recorder_rs = """use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;

""" + slice_file(lines, [(1229, 1452)])

ui_editor_rs = """use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;
use mygestures::config::{ActionType, Gesture};
use mygestures::config::generate_unique_id;
use crate::state::{AppState, EditorActionOption, CATEGORY_NAMES};
use crate::actions::{fetch_gnome_action_options, fetch_kde_action_options, get_static_action_options, action_matches};
use crate::ui::shortcut_recorder::open_shortcut_recorder;
use crate::ui::components::{draw_gesture_path, get_action_category_icon};

""" + slice_file(lines, [(1202, 1227), (1454, 2242)])

ui_settings_rs = """use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;
use crate::state::AppState;
use crate::daemon::{reload_daemon, start_daemon, stop_daemon, is_daemon_running};
use crate::system::{is_osd_enabled, set_osd_enabled, get_autostart_file_path, get_overlay_autostart_file_path, set_autostart_enabled, set_overlay_enabled};

""" + slice_file(lines, [(2301, 2708)])

ui_main_window_rs = """use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;
use mygestures::config::{Configuration, Gesture};
use crate::state::AppState;
use crate::ui::editor::open_gesture_editor;
use crate::ui::settings::open_settings_window;
use crate::ui::components::{create_gesture_row, show_confirm_dialog};
use crate::daemon::{start_daemon, stop_daemon, reload_daemon, is_daemon_running};

""" + slice_file(lines, [(1149, 1170), (1172, 1200), (2710, 2944)])

ui_overlay_rs = """use gtk::prelude::*;
use gtk::{cairo, gdk, gio, glib};
use gtk4 as gtk;
use futures_util::StreamExt;
use std::rc::Rc;
use std::cell::RefCell;
use mygestures::config::Gesture;
use mygestures::protractor::Point2D;
use crate::ui::components::draw_gesture_path;

""" + slice_file(lines, [(2946, 3298)])

main_rs = """mod state;
mod actions;
mod daemon;
mod system;
mod ui;

use gtk::prelude::*;
use gtk::{gio, glib};
use gtk4 as gtk;
use std::rc::Rc;
use std::cell::RefCell;
use mygestures::config::Configuration;
use state::AppState;
use ui::main_window::build_ui;
use ui::overlay::build_overlay_ui;

""" + slice_file(lines, [(3300, len(lines))])

ui_mod_rs = """pub mod components;
pub mod shortcut_recorder;
pub mod editor;
pub mod settings;
pub mod main_window;
pub mod overlay;
"""

files = {
    "src/bin/gestos/state.rs": state_rs,
    "src/bin/gestos/actions.rs": actions_rs,
    "src/bin/gestos/daemon.rs": daemon_rs,
    "src/bin/gestos/system.rs": system_rs,
    "src/bin/gestos/ui/components.rs": ui_components_rs,
    "src/bin/gestos/ui/shortcut_recorder.rs": ui_shortcut_recorder_rs,
    "src/bin/gestos/ui/editor.rs": ui_editor_rs,
    "src/bin/gestos/ui/settings.rs": ui_settings_rs,
    "src/bin/gestos/ui/main_window.rs": ui_main_window_rs,
    "src/bin/gestos/ui/overlay.rs": ui_overlay_rs,
    "src/bin/gestos/ui/mod.rs": ui_mod_rs,
    "src/bin/gestos/main.rs": main_rs,
}

for path, content in files.items():
    with open(path, "w") as f:
        f.write(content)

# We can remove the old gestos.rs now
os.remove("src/bin/gestos.rs")
print("Files successfully split!")
