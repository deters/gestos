//! The window a shell command is written in, for the action "Run Command in Shell" and an advanced
//! action's command steps: room for a long command or a script of several lines, and its
//! variables, which the rows it's for don't have.

use adw::prelude::*;
use gestos::command_variables::ShellCommand;
use gestos::shell_syntax::{inner_commands, spans, Kind};
use gtk4 as gtk;
use std::rc::Rc;

/// Opens the window over `parent`, with `command` to edit. Set gives the command written, which
/// can't be empty. Cancel leaves it as it was.
pub fn open_command_editor(parent: &gtk::Window, command: &ShellCommand, on_set: Rc<dyn Fn(ShellCommand)>) {
    let dialog = gtk::Window::new();
    dialog.set_transient_for(Some(parent));
    dialog.set_modal(true);
    dialog.set_destroy_with_parent(true);
    dialog.set_default_size(560, -1);
    dialog.set_title(Some("Edit Command"));
    crate::ui::components::close_with_keys(&dialog);

    let header = gtk::HeaderBar::new();
    header.set_show_title_buttons(false);
    let title_label = gtk::Label::new(Some("Edit Command"));
    title_label.add_css_class("title");
    header.set_title_widget(Some(&title_label));
    dialog.set_titlebar(Some(&header));

    let cancel_btn = gtk::Button::with_mnemonic("_Cancel");
    let dialog_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| dialog_cancel.destroy());
    header.pack_start(&cancel_btn);

    let set_btn = gtk::Button::with_mnemonic("_Set");
    set_btn.add_css_class("suggested-action");
    header.pack_end(&set_btn);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.add_css_class("dialog-content");
    content.set_margin_start(24);
    content.set_margin_end(24);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    dialog.set_child(Some(&content));

    let (field, view, placeholder, variables, check, menu) = command_parts(&dialog, command);
    content.append(&field);
    content.append(&variables);

    // Only once there's a command to run.
    set_btn.set_sensitive(!command.trim().is_empty());
    let set_shown = set_btn.clone();
    view.buffer().connect_changed(move |buffer| {
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        set_shown.set_sensitive(!text.trim().is_empty());
        placeholder.set_visible(buffer.char_count() == 0);
        menu.set_visible(ShellCommand::from(text.as_str()).is_shell());
    });
    let shortcuts = gtk::ShortcutController::new();
    let set_with_keys = set_btn.clone();
    shortcuts.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>Return"),
        Some(gtk::CallbackAction::new(move |_, _| {
            set_with_keys.activate();
            gtk::glib::Propagation::Stop
        })),
    ));
    view.add_controller(shortcuts);
    let dialog_set = dialog.clone();
    let buffer = view.buffer();
    set_btn.connect_clicked(move |_| {
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).trim().to_string();
        if text.is_empty() {
            return;
        }
        dialog_set.destroy();
        on_set(ShellCommand { text, variables: check.is_active() });
    });

    dialog.set_default_widget(Some(&set_btn));
    dialog.present();
    view.grab_focus();
}

/// The box a command is written in, with an example while it's empty, and under it what gives it
/// the variables. The menu of variables shows only for a shell's command.
fn command_parts(
    window: &gtk::Window,
    command: &ShellCommand,
) -> (gtk::Overlay, gtk::TextView, gtk::Label, gtk::Box, gtk::CheckButton, gtk::MenuButton) {
    // Several lines, as a script has, so Enter starts a new line. Tab moves on to the next control,
    // as everywhere else, rather than being typed.
    let view = gtk::TextView::new();
    view.buffer().set_text(command);
    view.add_css_class("monospace");
    view.set_wrap_mode(gtk::WrapMode::WordChar);
    view.set_accepts_tab(false);
    view.set_top_margin(8);
    view.set_bottom_margin(8);
    view.set_left_margin(8);
    view.set_right_margin(8);
    view.update_property(&[gtk::accessible::Property::Label("Command")]);
    highlight_shell(&view.buffer(), window);
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_child(Some(&view));
    scrolled.set_has_frame(true);
    scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
    scrolled.set_min_content_height(160);
    scrolled.set_max_content_height(400);
    scrolled.set_propagate_natural_height(true);
    // Made taller with the window, for a long script.
    scrolled.set_vexpand(true);
    // An example while it's empty, as a text field has.
    let placeholder = gtk::Label::new(Some("e.g. firefox"));
    placeholder.add_css_class("monospace");
    placeholder.add_css_class("dim-label");
    placeholder.set_halign(gtk::Align::Start);
    placeholder.set_valign(gtk::Align::Start);
    placeholder.set_margin_start(9);
    placeholder.set_margin_top(9);
    placeholder.set_can_target(false);
    placeholder.set_visible(command.is_empty());
    let field = gtk::Overlay::new();
    field.set_child(Some(&scrolled));
    field.add_overlay(&placeholder);

    let (variables, check, menu) = crate::ui::variables_menu::variables_controls(
        &view,
        command.variables,
        crate::ui::variables_menu::VariablesFor::Command,
    );
    variables.set_halign(gtk::Align::Start);
    // The menu writes the variables as a shell reads them, which a script for another program,
    // like #!/usr/bin/python3, doesn't.
    menu.set_visible(command.is_shell());
    (field, view, placeholder, variables, check, menu)
}

/// A command written in place, in the details of "Run Command in Shell", with what gives it the
/// variables. `changed` is given the command each time it changes, unless it's empty.
pub fn command_field(window: &gtk::Window, command: &ShellCommand, changed: Rc<dyn Fn(ShellCommand)>) -> gtk::Box {
    let (field, view, placeholder, variables, check, menu) = command_parts(window, command);
    let scrolled = field.child().and_downcast::<gtk::ScrolledWindow>();
    if let Some(scrolled) = scrolled {
        scrolled.set_min_content_height(140);
        scrolled.set_max_content_height(240);
    }
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&field);
    content.append(&variables);
    let tell: Rc<dyn Fn()> = {
        let (buffer, check) = (view.buffer(), check.clone());
        Rc::new(move || {
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).trim().to_string();
            if !text.is_empty() {
                changed(ShellCommand { text, variables: check.is_active() });
            }
        })
    };
    view.buffer().connect_changed({
        let tell = Rc::clone(&tell);
        move |buffer| {
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
            placeholder.set_visible(buffer.char_count() == 0);
            menu.set_visible(ShellCommand::from(text.as_str()).is_shell());
            tell();
        }
    });
    check.connect_toggled(move |_| tell());
    content
}

/// The colors of a command's parts, for a light style and a dark one, from GNOME's palette. The
/// commands inside it, as `$(…)` is, have colors of their own for their text, keywords and quoted
/// text, and share the others, so a variable or a function looks the same anywhere. Plain text outside them
/// keeps the text's own color.
fn color_of(kind: Option<Kind>, inner: bool, dark: bool) -> &'static str {
    match (kind, inner, dark) {
        (None, _, false) => "#865e3c",
        (None, _, true) => "#cdab8f",
        (Some(Kind::Keyword), false, false) => "#813d9c",
        (Some(Kind::Keyword), false, true) => "#dc8add",
        (Some(Kind::Keyword), true, false) => "#a51d2d",
        (Some(Kind::Keyword), true, true) => "#f66151",
        (Some(Kind::Quoted), false, false) => "#26a269",
        (Some(Kind::Quoted), false, true) => "#8ff0a4",
        (Some(Kind::Quoted), true, false) => "#9c6e03",
        (Some(Kind::Quoted), true, true) => "#f8e45c",
        // GNOME's palette has no magenta, and its purple is the keywords'.
        (Some(Kind::Function), _, false) => "#b0187e",
        (Some(Kind::Function), _, true) => "#f28cd2",
        (Some(Kind::Variable), _, false) => "#1c71d8",
        (Some(Kind::Variable), _, true) => "#99c1f1",
        (Some(Kind::Comment), _, false) => "#77767b",
        (Some(Kind::Comment), _, true) => "#9a9996",
        (Some(Kind::Operator), _, false) => "#c64600",
        (Some(Kind::Operator), _, true) => "#ffbe6f",
    }
}

/// Colors a command's keywords, function names, quoted text, variables, comments and operators as
/// it's written, and the commands inside it in colors of their own, for the style in use, light or
/// dark, which change with it while `window` is open.
fn highlight_shell(buffer: &gtk::TextBuffer, window: &gtk::Window) {
    let new_tag = || buffer.create_tag(None, &[]).expect("a tag without a name");
    // Made first, so the parts inside a command inside are shown in their own colors over it.
    let inner_text = new_tag();
    let kinds = [Kind::Quoted, Kind::Keyword, Kind::Function, Kind::Operator, Kind::Comment, Kind::Variable];
    let tags: Vec<(Kind, bool, gtk::TextTag)> = [false, true]
        .into_iter()
        .flat_map(|inner| kinds.into_iter().map(move |kind| (kind, inner)))
        .map(|(kind, inner)| (kind, inner, new_tag()))
        .collect();
    let style = adw::StyleManager::default();
    let color = {
        let tags = tags.clone();
        let inner_text = inner_text.clone();
        move |style: &adw::StyleManager| {
            inner_text.set_foreground(Some(color_of(None, true, style.is_dark())));
            for (kind, inner, tag) in &tags {
                tag.set_foreground(Some(color_of(Some(*kind), *inner, style.is_dark())));
                if *kind == Kind::Comment {
                    tag.set_style(gtk::pango::Style::Italic);
                }
            }
        }
    };
    color(&style);
    let recolor = std::cell::Cell::new(Some(style.connect_dark_notify(color)));
    window.connect_destroy(move |_| {
        if let Some(recolor) = recolor.take() {
            style.disconnect(recolor);
        }
    });

    let paint = move |buffer: &gtk::TextBuffer| {
        let (start, end) = buffer.bounds();
        for tag in tags.iter().map(|(_, _, tag)| tag).chain([&inner_text]) {
            buffer.remove_tag(tag, &start, &end);
        }
        let text = buffer.text(&start, &end, false);
        let apply = |tag: &gtk::TextTag, from: usize, to: usize| {
            buffer.apply_tag(tag, &buffer.iter_at_offset(from as i32), &buffer.iter_at_offset(to as i32));
        };
        let commands = inner_commands(&text);
        for command in &commands {
            apply(&inner_text, command.start, command.end);
        }
        for span in spans(&text) {
            let inner = commands.iter().any(|c| c.start <= span.start && span.end <= c.end);
            let Some((_, _, tag)) = tags.iter().find(|(kind, i, _)| *kind == span.kind && *i == inner) else {
                continue;
            };
            apply(tag, span.start, span.end);
        }
    };
    paint(buffer);
    buffer.connect_changed(paint);
}
