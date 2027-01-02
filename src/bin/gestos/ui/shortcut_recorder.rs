use gtk::prelude::*;
use gtk::{gdk, glib};
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Records a shortcut into the entry. The notice, if given, is asked what to say about the keys
/// recorded, which can be set all the same.
pub fn open_shortcut_recorder(
    parent: &gtk::Window,
    gesture_name: &str,
    entry: &gtk::Entry,
    notice: Option<Rc<dyn Fn(&str) -> Option<String>>>,
    udn: Rc<dyn Fn() + 'static>,
) {
    let dialog = gtk::Window::new();
    dialog.set_transient_for(Some(parent));
    dialog.set_modal(true);
    dialog.set_default_size(440, 300);
    dialog.set_resizable(false);

    // Every key is recorded, Escape and Backspace too, as apps use them, so the buttons are what
    // cancel and clear it.
    let header = gtk::HeaderBar::new();
    header.set_show_title_buttons(false);
    let title_label = gtk::Label::new(Some("Set Shortcut"));
    title_label.add_css_class("title");
    header.set_title_widget(Some(&title_label));
    dialog.set_titlebar(Some(&header));

    let cancel_btn = gtk::Button::with_label("Cancel");
    let dialog_cancel_clone = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dialog_cancel_clone.destroy();
    });
    header.pack_start(&cancel_btn);

    // Only once there's a shortcut to set.
    let set_btn = gtk::Button::with_label("Set");
    set_btn.add_css_class("suggested-action");
    set_btn.set_sensitive(false);
    header.pack_end(&set_btn);

    let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 0);
    wrapper.add_css_class("dialog-content");
    wrapper.set_vexpand(true);
    wrapper.set_hexpand(true);

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 16);
    vbox.set_margin_start(24);
    vbox.set_margin_end(24);
    vbox.set_margin_top(24);
    vbox.set_margin_bottom(24);
    vbox.set_valign(gtk::Align::Center);
    vbox.set_halign(gtk::Align::Center);
    vbox.set_vexpand(true);
    vbox.set_hexpand(true);

    wrapper.append(&vbox);

    // A new gesture has no name yet.
    let prompt_label = gtk::Label::new(None);
    if gesture_name.is_empty() {
        prompt_label.set_text("Enter the new shortcut");
    } else {
        let escaped_name = glib::markup_escape_text(gesture_name);
        prompt_label.set_markup(&format!(
            "Enter new shortcut to change <b>{}</b>",
            escaped_name
        ));
    }
    prompt_label.set_wrap(true);
    prompt_label.set_justify(gtk::Justification::Center);
    vbox.append(&prompt_label);

    // Initial keyboard image
    let kb_image = gtk::Image::from_icon_name("input-keyboard-symbolic");
    kb_image.set_pixel_size(96);
    kb_image.set_opacity(0.8);
    kb_image.set_margin_top(8);
    kb_image.set_margin_bottom(8);
    vbox.append(&kb_image);

    // Container for displaying the keycaps combination
    let shortcut_display_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    shortcut_display_box.set_halign(gtk::Align::Center);
    shortcut_display_box.set_valign(gtk::Align::Center);
    shortcut_display_box.set_margin_top(24);
    shortcut_display_box.set_margin_bottom(24);
    shortcut_display_box.set_visible(false);
    vbox.append(&shortcut_display_box);

    let notice_label = gtk::Label::new(None);
    notice_label.set_wrap(true);
    notice_label.set_justify(gtk::Justification::Center);
    notice_label.set_visible(false);
    vbox.append(&notice_label);

    // A shortcut that's set can be taken away.
    let clear_btn = gtk::Button::with_label("Clear Shortcut");
    clear_btn.add_css_class("flat");
    clear_btn.set_halign(gtk::Align::Center);
    clear_btn.set_visible(!entry.text().is_empty());
    let entry_clear = entry.clone();
    let udn_clear = Rc::clone(&udn);
    let dialog_clear = dialog.clone();
    clear_btn.connect_clicked(move |_| {
        entry_clear.set_text("");
        udn_clear();
        dialog_clear.destroy();
    });
    vbox.append(&clear_btn);

    dialog.set_child(Some(&wrapper));

    // Captured key combination state
    let captured_combination = Rc::new(RefCell::new(None::<String>));

    // Set button click callback
    let captured_save = Rc::clone(&captured_combination);
    let entry_save = entry.clone();
    let udn_save = Rc::clone(&udn);
    let dialog_save = dialog.clone();
    set_btn.connect_clicked(move |_| {
        if let Some(ref combo_str) = *captured_save.borrow() {
            entry_save.set_text(combo_str);
            udn_save();
        }
        dialog_save.destroy();
    });

    // Keys are caught before the window's own handling, which would move the focus with Tab or
    // press a button with Enter.
    let key_controller = gtk::EventControllerKey::new();
    key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);

    // Shows a combination and keeps it as the one to set, or only shows it while it's held.
    let show: Rc<dyn Fn(&[&str], Option<&str>, bool)> = {
        let captured = Rc::clone(&captured_combination);
        let kb_image = kb_image.clone();
        let display_box = shortcut_display_box.clone();
        let set_btn = set_btn.clone();
        let clear_btn = clear_btn.clone();
        Rc::new(move |modifiers: &[&str], key: Option<&str>, keep: bool| {
            if keep {
                let combo: Vec<&str> = modifiers.iter().copied().chain(key).collect();
                let combo = combo.join("+");
                let said = notice.as_ref().and_then(|notice| notice(&combo));
                notice_label.set_text(said.as_deref().unwrap_or_default());
                notice_label.set_visible(said.is_some());
                *captured.borrow_mut() = Some(combo);
                set_btn.set_sensitive(true);
            }
            clear_btn.set_visible(false);
            kb_image.set_visible(false);
            while let Some(child) = display_box.first_child() {
                display_box.remove(&child);
            }
            let shown = modifiers.iter().map(|m| if *m == "Control" { "Ctrl" } else { m });
            let key = key.map(|key| if key.len() == 1 { key.to_uppercase() } else { key.to_string() });
            for (i, part) in shown.map(str::to_string).chain(key).enumerate() {
                if i > 0 {
                    let plus = gtk::Label::new(Some("+"));
                    plus.set_opacity(0.6);
                    display_box.append(&plus);
                }
                let label = gtk::Label::new(Some(&part));
                label.add_css_class("keycap");
                display_box.append(&label);
            }
            display_box.set_visible(true);
        })
    };

    // The modifiers pressed since none were held, and whether another key came with them.
    // Modifiers alone, like Ctrl+Super, are a shortcut too, set once they're let go.
    let held = Rc::new(RefCell::new(Vec::<&'static str>::new()));
    let with_key = Rc::new(Cell::new(false));

    {
        let held = Rc::clone(&held);
        let with_key = Rc::clone(&with_key);
        let show = Rc::clone(&show);
        key_controller.connect_key_pressed(move |_, keyval, _keycode, state| {
            if let Some(modifier) = modifier_name(keyval) {
                // The first modifier of a new combination.
                if modifiers_in(state).is_empty() {
                    held.borrow_mut().clear();
                    with_key.set(false);
                }
                let mut held = held.borrow_mut();
                if !held.contains(&modifier) {
                    held.push(modifier);
                }
                if !with_key.get() {
                    show(&in_order(&held), None, false);
                }
                return glib::Propagation::Stop;
            }
            with_key.set(true);
            // Page Down shares its keysym with the alias "Next", which the daemon reads as the
            // media key, so the page keys are always named explicitly.
            // Shift+Tab reports a key of its own, which is Tab with the Shift already listed.
            let mut key_name = match keyval {
                gdk::Key::Page_Up => "Page_Up".to_string(),
                gdk::Key::Page_Down => "Page_Down".to_string(),
                gdk::Key::ISO_Left_Tab => "Tab".to_string(),
                _ => keyval.name().map(|s| s.to_string()).unwrap_or_default(),
            };
            if key_name.len() == 1 {
                key_name = key_name.to_uppercase();
            }
            let modifiers = in_order(&modifiers_in(state));
            show(&modifiers, (!key_name.is_empty()).then_some(key_name.as_str()), true);
            glib::Propagation::Stop
        });
    }
    {
        key_controller.connect_key_released(move |_, keyval, _keycode, _state| {
            // The first modifier let go ends a combination of modifiers alone.
            if modifier_name(keyval).is_some() && !with_key.get() && !held.borrow().is_empty() {
                let modifiers = in_order(&held.borrow());
                show(&modifiers, None, true);
                with_key.set(true);
            }
        });
    }
    // Shortcuts the desktop keeps for itself, like Ctrl+Alt+Up to change workspaces, reach the
    // window too while it's open, as in GNOME Settings. On X11 that's done by taking the keyboard.
    dialog.connect_map(|dialog| {
        if let Some(toplevel) = dialog.surface().and_downcast::<gdk::Toplevel>() {
            toplevel.inhibit_system_shortcuts(None::<&gdk::Event>);
        }
    });
    dialog.connect_unmap(|dialog| {
        if let Some(toplevel) = dialog.surface().and_downcast::<gdk::Toplevel>() {
            toplevel.restore_system_shortcuts();
        }
    });
    dialog.add_controller(key_controller);
    dialog.present();
}

/// A custom shortcut's keys, large, in its details. Clicking them records new ones in place, as
/// "Set Shortcut" does: the next keys pressed are set, unless the notice has something to say about
/// them, which is said with a button that sets them all the same. Escape, a click on them, or the
/// focus leaving them stops. With `record_now`, it starts recording as soon as it shows.
pub fn keys_area(
    keys: &str,
    notice: Rc<dyn Fn(&str) -> Option<String>>,
    on_set: Rc<dyn Fn(String)>,
    record_now: bool,
) -> gtk::Box {
    let area = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let button = gtk::Button::new();
    button.set_size_request(-1, 140);
    button.set_hexpand(true);
    area.append(&button);
    let notice_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let notice_label = gtk::Label::new(None);
    notice_label.set_wrap(true);
    notice_label.set_xalign(0.0);
    notice_label.set_hexpand(true);
    notice_row.append(&notice_label);
    let set_button = gtk::Button::with_mnemonic("_Set");
    set_button.add_css_class("suggested-action");
    set_button.set_valign(gtk::Align::Center);
    notice_row.append(&set_button);
    notice_row.set_visible(false);
    area.append(&notice_row);

    let keys = keys.to_string();
    let recording = Rc::new(Cell::new(false));
    // The keys pressed that there's something to say about, to set with the button.
    let captured = Rc::new(RefCell::new(None::<String>));

    // What the button shows: the keys set, or while recording, those held.
    let show: Rc<dyn Fn(Option<&str>)> = {
        let (button, recording, keys) = (button.clone(), Rc::clone(&recording), keys.clone());
        Rc::new(move |held: Option<&str>| {
            let inside = gtk::Box::new(gtk::Orientation::Vertical, 10);
            inside.set_valign(gtk::Align::Center);
            inside.set_halign(gtk::Align::Center);
            for class in ["gesture-missing", "gesture-drawn", "keys-recording"] {
                button.remove_css_class(class);
            }
            let keyboard = || {
                let icon = gtk::Image::from_icon_name("input-keyboard-symbolic");
                icon.set_pixel_size(32);
                icon.add_css_class("accent");
                icon
            };
            if recording.get() {
                button.add_css_class("keys-recording");
                match held.filter(|held| !held.is_empty()) {
                    Some(held) => inside.append(&crate::ui::keyboard_steps::keycaps(held)),
                    None => inside.append(&keyboard()),
                }
                let say = gtk::Label::new(Some("Press the new shortcut. Escape stops."));
                say.add_css_class("dim-label");
                inside.append(&say);
                button.update_property(&[gtk::accessible::Property::Label("Press the new shortcut")]);
            } else if keys.is_empty() {
                button.add_css_class("gesture-missing");
                inside.append(&keyboard());
                inside.append(&gtk::Label::new(Some("Click to record the shortcut")));
                button.update_property(&[gtk::accessible::Property::Label("Record the shortcut")]);
            } else {
                button.add_css_class("gesture-drawn");
                inside.append(&crate::ui::keyboard_steps::keycaps(&keys));
                button.update_property(&[gtk::accessible::Property::Label("Record a new shortcut")]);
            }
            button.set_child(Some(&inside));
        })
    };

    // Shortcuts the desktop keeps for itself, like Ctrl+Alt+Up, reach it too while it records, as
    // in the window "Set Shortcut".
    let inhibit = |widget: &gtk::Button, on: bool| {
        let toplevel = widget.root().and_then(|root| root.surface()).and_downcast::<gdk::Toplevel>();
        if let Some(toplevel) = toplevel {
            if on {
                toplevel.inhibit_system_shortcuts(None::<&gdk::Event>);
            } else {
                toplevel.restore_system_shortcuts();
            }
        }
    };
    let start: Rc<dyn Fn()> = {
        let (button, recording, captured, notice_row, show) =
            (button.clone(), Rc::clone(&recording), Rc::clone(&captured), notice_row.clone(), Rc::clone(&show));
        Rc::new(move || {
            if recording.get() {
                return;
            }
            recording.set(true);
            *captured.borrow_mut() = None;
            notice_row.set_visible(false);
            button.grab_focus();
            inhibit(&button, true);
            show(None);
        })
    };
    let stop: Rc<dyn Fn()> = {
        let (button, recording, show) = (button.clone(), Rc::clone(&recording), Rc::clone(&show));
        Rc::new(move || {
            if !recording.get() {
                return;
            }
            recording.set(false);
            inhibit(&button, false);
            show(None);
        })
    };
    // Set once this has had its turn, as setting them makes the details, with this, again.
    let set_later = {
        let on_set = Rc::clone(&on_set);
        move |keys: String| {
            let on_set = Rc::clone(&on_set);
            glib::idle_add_local_once(move || on_set(keys));
        }
    };

    button.connect_clicked({
        let (recording, start, stop) = (Rc::clone(&recording), Rc::clone(&start), Rc::clone(&stop));
        move |_| if recording.get() { stop() } else { start() }
    });
    set_button.connect_clicked({
        let (captured, set_later, notice_row, stop) = (Rc::clone(&captured), set_later.clone(), notice_row.clone(), Rc::clone(&stop));
        move |_| {
            stop();
            notice_row.set_visible(false);
            if let Some(keys) = captured.borrow_mut().take() {
                set_later(keys);
            }
        }
    });
    let focus = gtk::EventControllerFocus::new();
    focus.connect_leave({
        let stop = Rc::clone(&stop);
        move |_| stop()
    });
    button.add_controller(focus);

    // Keys are caught before the window's own handling, which would move the focus with Tab, press
    // the button with Enter, or close the window with Escape.
    let key_controller = gtk::EventControllerKey::new();
    key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    // The modifiers pressed since none were held, and whether another key came with them.
    // Modifiers alone, like Ctrl+Super, are a shortcut too, set once they're let go.
    let held = Rc::new(RefCell::new(Vec::<&'static str>::new()));
    let with_key = Rc::new(Cell::new(false));
    // Keeps a combination: sets it, or with something to say about it, says it.
    let keep: Rc<dyn Fn(String)> = {
        let (captured, notice_row, notice_label, stop, show) =
            (Rc::clone(&captured), notice_row.clone(), notice_label.clone(), Rc::clone(&stop), Rc::clone(&show));
        Rc::new(move |combo: String| match notice(&combo) {
            Some(said) => {
                notice_label.set_text(&said);
                notice_row.set_visible(true);
                show(Some(&combo));
                *captured.borrow_mut() = Some(combo);
            }
            None => {
                stop();
                set_later(combo);
            }
        })
    };
    {
        let (held, with_key, recording, stop, show, keep) =
            (Rc::clone(&held), Rc::clone(&with_key), Rc::clone(&recording), Rc::clone(&stop), Rc::clone(&show), Rc::clone(&keep));
        key_controller.connect_key_pressed(move |_, keyval, _keycode, state| {
            if !recording.get() {
                return glib::Propagation::Proceed;
            }
            if keyval == gdk::Key::Escape && modifiers_in(state).is_empty() {
                stop();
                return glib::Propagation::Stop;
            }
            if let Some(modifier) = modifier_name(keyval) {
                if modifiers_in(state).is_empty() {
                    held.borrow_mut().clear();
                    with_key.set(false);
                }
                let mut held = held.borrow_mut();
                if !held.contains(&modifier) {
                    held.push(modifier);
                }
                if !with_key.get() {
                    show(Some(&in_order(&held).join("+")));
                }
                return glib::Propagation::Stop;
            }
            with_key.set(true);
            // Named as the window "Set Shortcut" names them.
            let mut key_name = match keyval {
                gdk::Key::Page_Up => "Page_Up".to_string(),
                gdk::Key::Page_Down => "Page_Down".to_string(),
                gdk::Key::ISO_Left_Tab => "Tab".to_string(),
                _ => keyval.name().map(|s| s.to_string()).unwrap_or_default(),
            };
            if key_name.len() == 1 {
                key_name = key_name.to_uppercase();
            }
            if key_name.is_empty() {
                return glib::Propagation::Stop;
            }
            let combo: Vec<&str> = in_order(&modifiers_in(state)).into_iter().chain([key_name.as_str()]).collect();
            keep(combo.join("+"));
            glib::Propagation::Stop
        });
    }
    {
        let recording = Rc::clone(&recording);
        key_controller.connect_key_released(move |_, keyval, _keycode, _state| {
            // The first modifier let go ends a combination of modifiers alone.
            if recording.get() && modifier_name(keyval).is_some() && !with_key.get() && !held.borrow().is_empty() {
                let combo = in_order(&held.borrow()).join("+");
                with_key.set(true);
                keep(combo);
            }
        });
    }
    button.add_controller(key_controller);
    show(None);
    if record_now {
        let start = Rc::clone(&start);
        button.connect_map(move |_| {
            let start = Rc::clone(&start);
            glib::idle_add_local_once(move || start());
        });
    }
    area
}

/// The modifier a key is, by the name shortcuts give it. Meta is Alt, as most keyboards have it.
fn modifier_name(keyval: gdk::Key) -> Option<&'static str> {
    match keyval {
        gdk::Key::Control_L | gdk::Key::Control_R => Some("Control"),
        gdk::Key::Alt_L | gdk::Key::Alt_R | gdk::Key::Meta_L | gdk::Key::Meta_R => Some("Alt"),
        gdk::Key::Shift_L | gdk::Key::Shift_R => Some("Shift"),
        gdk::Key::Super_L | gdk::Key::Super_R | gdk::Key::Hyper_L | gdk::Key::Hyper_R => {
            Some("Super")
        }
        _ => None,
    }
}

/// The modifiers held as a key is pressed. On X11, Alt can be reported as Meta, and Super as Hyper,
/// depending on how the keyboard is set up.
fn modifiers_in(state: gdk::ModifierType) -> Vec<&'static str> {
    let mut modifiers = Vec::new();
    if state.contains(gdk::ModifierType::CONTROL_MASK) {
        modifiers.push("Control");
    }
    if state.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::META_MASK) {
        modifiers.push("Alt");
    }
    if state.contains(gdk::ModifierType::SHIFT_MASK) {
        modifiers.push("Shift");
    }
    if state.intersects(gdk::ModifierType::SUPER_MASK | gdk::ModifierType::HYPER_MASK) {
        modifiers.push("Super");
    }
    modifiers
}

/// Modifiers in the order shortcuts name them: Ctrl, Alt, Shift, Super.
fn in_order(modifiers: &[&'static str]) -> Vec<&'static str> {
    ["Control", "Alt", "Shift", "Super"]
        .into_iter()
        .filter(|modifier| modifiers.contains(modifier))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_are_named_in_order_whatever_order_they_were_pressed() {
        assert_eq!(in_order(&["Super", "Control"]), ["Control", "Super"]);
        assert_eq!(in_order(&["Super", "Alt", "Control"]), ["Control", "Alt", "Super"]);
    }

    #[test]
    fn alt_and_super_are_found_however_x11_reports_them() {
        let state = gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::META_MASK
            | gdk::ModifierType::HYPER_MASK;
        assert_eq!(modifiers_in(state), ["Control", "Alt", "Super"]);
        assert_eq!(modifier_name(gdk::Key::Meta_L), Some("Alt"));
        assert_eq!(modifier_name(gdk::Key::Super_R), Some("Super"));
        assert_eq!(modifier_name(gdk::Key::Up), None);
    }
}
