//! The "Welcome to Gestos" window, which opens the first time Gestos does, as the onboarding designs
//! have it, and as on macOS (`macos/Sources/Welcome.swift`): what Gestos does, with a wordless
//! animation, then which mouse button draws, an action for a first gesture, drawing it, and trying
//! it, which runs nothing. Linux needs no permission step. The main window stays hidden while it's
//! open, and shows when it ends. "Skip" or closing the window ends it; Settings opens it again.

use crate::state::{AppState, EditorActionOption};
use crate::ui::gesture_recorder::{has_drawing, listen, similar_gesture, Drawing, Listening};
use gestos::config::ActionType;
use gestos::modifiers::Modifiers;
use gestos::protractor::Point2D;
use gtk::glib;
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Hello,
    Button,
    Action,
    Draw,
    Test,
}

const STEPS: [Step; 5] = [Step::Hello, Step::Button, Step::Action, Step::Draw, Step::Test];

impl Step {
    fn name(self) -> &'static str {
        match self {
            Step::Hello => "hello",
            Step::Button => "button",
            Step::Action => "action",
            Step::Draw => "draw",
            Step::Test => "test",
        }
    }
}

/// An action offered for a first gesture, and a shape that suits it.
#[derive(Clone)]
struct FirstAction {
    option: EditorActionOption,
    shape: Vec<(f64, f64)>,
}

/// "Close Window", "Back" and "Show Overview", as on macOS, with an L, a line to the left and a
/// line up.
fn first_actions() -> Vec<FirstAction> {
    let options = crate::actions::get_static_action_options();
    let wanted: [(fn(&ActionType) -> bool, Vec<(f64, f64)>); 3] = [
        (|a| matches!(a, ActionType::Kill), vec![(0.0, 0.0), (0.0, 100.0), (100.0, 100.0)]),
        (|a| matches!(a, ActionType::Keypress(keys) if keys == "Alt+Left"), vec![(100.0, 0.0), (0.0, 0.0)]),
        (|a| matches!(a, ActionType::ShowOverview), vec![(0.0, 100.0), (0.0, 0.0)]),
    ];
    wanted
        .into_iter()
        .filter_map(|(is, shape)| {
            let option = options.iter().find(|o| is(&o.action_type))?.clone();
            Some(FirstAction { option, shape })
        })
        .collect()
}

/// Where it's kept that the welcome was seen: finished, skipped or closed.
fn seen_file() -> std::path::PathBuf {
    gestos::config::config_home().join("gestos").join("welcomed")
}

/// Whether Gestos opens it: only once, and only for someone without gestures, so it doesn't open for
/// someone who updates Gestos.
pub fn is_needed(state: &AppState) -> bool {
    !seen_file().exists() && state.config.gestures.iter().all(|gesture| gesture.is_deleted)
}

fn seen() {
    let file = seen_file();
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(file, "");
}

/// The window and where it is.
struct Welcome {
    state: Weak<RefCell<AppState>>,
    window: gtk::Window,
    stack: gtk::Stack,
    step: Cell<Step>,
    actions: Vec<FirstAction>,
    picked: Cell<usize>,
    /// The gesture made here, by its name, and its drawing.
    made: RefCell<Option<(String, Drawing)>>,
    /// The last drawing on the step that draws, which "Set" keeps, and the last one tried.
    drawing: RefCell<Option<Drawing>>,
    tried: RefCell<Option<(Drawing, Option<String>)>>,
    /// The drawing as it's drawn, and whether one is.
    points: Rc<RefCell<Vec<Point2D>>>,
    is_recording: Rc<Cell<bool>>,
    drawn_on_screen: Rc<Cell<bool>>,
    held: Cell<Modifiers>,
    listening: RefCell<Option<Listening>>,
    /// What shows the drawing on each step, and what's said under it.
    draw_area: gtk::DrawingArea,
    demo: gtk::Box,
    draw_caption: gtk::Label,
    test_area: gtk::DrawingArea,
    test_result: gtk::Label,
    test_note: gtk::Label,
    button_cards: RefCell<Vec<(i32, gtk::ToggleButton)>>,
    action_rows: RefCell<Vec<gtk::CheckButton>>,
    demo_shape: Rc<RefCell<Vec<(f64, f64)>>>,
    /// The footer.
    dots: gtk::Label,
    skip: gtk::Button,
    back: gtk::Button,
    another: gtk::Button,
    next: gtk::Button,
    /// Whether the tour follows, once it's done.
    tour: Cell<bool>,
}

/// Opens it, from the start, with the main window hidden until it ends.
pub fn open(state_rc: &Rc<RefCell<AppState>>) {
    let main = state_rc.borrow().window.clone();
    main.set_visible(false);
    let window = gtk::Window::new();
    window.set_application(main.application().as_ref());
    window.set_title(Some("Welcome to Gestos"));
    window.set_default_size(680, 600);
    window.set_resizable(false);
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new("Welcome to Gestos", "")));
    window.set_titlebar(Some(&header));
    crate::ui::components::close_with_keys(&window);

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_vexpand(true);

    let draw_area = gtk::DrawingArea::new();
    draw_area.set_content_height(240);
    let test_area = gtk::DrawingArea::new();
    test_area.set_content_height(210);
    let (demo_area, demo_shape) = crate::ui::gesture_demo::area(200);
    let demo = gtk::Box::new(gtk::Orientation::Vertical, 6);
    demo.append(&demo_area);

    let welcome = Rc::new(Welcome {
        state: Rc::downgrade(state_rc),
        window: window.clone(),
        stack: stack.clone(),
        step: Cell::new(Step::Hello),
        actions: first_actions(),
        picked: Cell::new(0),
        made: RefCell::default(),
        drawing: RefCell::default(),
        tried: RefCell::default(),
        points: Rc::default(),
        is_recording: Rc::default(),
        drawn_on_screen: Rc::default(),
        held: Cell::default(),
        listening: RefCell::default(),
        draw_area,
        demo,
        draw_caption: caption(),
        test_area,
        test_result: gtk::Label::new(None),
        test_note: caption(),
        button_cards: RefCell::default(),
        action_rows: RefCell::default(),
        demo_shape,
        dots: gtk::Label::new(None),
        skip: gtk::Button::with_mnemonic("_Skip"),
        back: gtk::Button::with_mnemonic("_Back"),
        another: gtk::Button::with_mnemonic("_Make Another Gesture"),
        next: gtk::Button::new(),
        tour: Cell::new(false),
    });

    for (step, page) in [
        (Step::Hello, welcome.hello_page()),
        (Step::Button, welcome.button_page()),
        (Step::Action, welcome.action_page()),
        (Step::Draw, welcome.draw_page()),
        (Step::Test, welcome.test_page()),
    ] {
        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_hscrollbar_policy(gtk::PolicyType::Never);
        page.set_margin_start(40);
        page.set_margin_end(40);
        page.set_margin_top(24);
        page.set_margin_bottom(24);
        scrolled.set_child(Some(&page));
        stack.add_named(&scrolled, Some(step.name()));
    }

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("main-window-content");
    content.append(&stack);
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    content.append(&welcome.footer());
    window.set_child(Some(&content));

    {
        let weak = Rc::downgrade(&welcome);
        window.connect_close_request(move |_| {
            if let Some(welcome) = weak.upgrade() {
                welcome.ended();
            }
            glib::Propagation::Proceed
        });
    }
    // Kept as long as the window is.
    let kept = RefCell::new(Some(Rc::clone(&welcome)));
    window.connect_destroy(move |_| drop(kept.take()));

    welcome.show_step(Step::Hello);
    window.present();
}

fn caption() -> gtk::Label {
    let label = gtk::Label::new(None);
    label.add_css_class("dim-label");
    label.set_wrap(true);
    label.set_xalign(0.0);
    label
}

fn caption_with(text: &str) -> gtk::Label {
    let label = caption();
    label.set_text(text);
    label
}

fn heading(title: &str, text: &str) -> (gtk::Box, gtk::Label, gtk::Label) {
    let heading = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("title-1");
    title_label.set_xalign(0.0);
    title_label.set_wrap(true);
    let text_label = gtk::Label::new(Some(text));
    text_label.add_css_class("title-4");
    text_label.add_css_class("dim-label");
    text_label.set_xalign(0.0);
    text_label.set_wrap(true);
    heading.append(&title_label);
    heading.append(&text_label);
    (heading, title_label, text_label)
}

/// A box a drawing shows in, with a dashed edge.
fn framed(area: &gtk::DrawingArea) -> gtk::Box {
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("welcome-drawing");
    frame.append(area);
    frame
}

fn button_name(button: i32) -> String {
    crate::ui::settings::DRAW_BUTTONS
        .iter()
        .find(|(_, number)| *number == button)
        .map_or_else(|| format!("button {button}"), |(name, _)| name.to_lowercase())
}

fn to_points(shape: &[(f64, f64)]) -> Vec<Point2D> {
    shape.iter().map(|&(x, y)| Point2D { x, y }).collect()
}

impl Welcome {
    fn state(&self) -> Option<Rc<RefCell<AppState>>> {
        self.state.upgrade()
    }

    fn draw_button(&self) -> i32 {
        self.state()
            .and_then(|state| state.borrow().config.button)
            .unwrap_or(crate::ui::settings::DEFAULT_DRAW_BUTTON)
    }

    fn picked(&self) -> Option<&FirstAction> {
        self.actions.get(self.picked.get())
    }

    // --- The steps ---

    /// What Gestos is, in a sentence, before anything is asked.
    fn hello_page(&self) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 18);
        let title = gtk::Label::new(Some("Welcome to Gestos"));
        title.add_css_class("title-1");
        page.append(&title);
        let text = gtk::Label::new(Some(
            "Draw a shape with the mouse, and Gestos runs the action that you gave it, such as closing a window or going back a page.",
        ));
        text.add_css_class("title-4");
        text.add_css_class("dim-label");
        text.set_wrap(true);
        text.set_justify(gtk::Justification::Center);
        text.set_max_width_chars(50);
        page.append(&text);
        page.append(&crate::ui::welcome_animation::area());
        page
    }

    fn button_page(self: &Rc<Self>) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 16);
        let (heading, _, _) = heading(
            "Which mouse button draws gestures?",
            "Hold the button down, move the mouse to draw a shape, then let go. Gestos runs the action that has that shape.",
        );
        page.append(&heading);
        let cards = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        cards.set_homogeneous(true);
        let mut first: Option<gtk::ToggleButton> = None;
        for (name, number) in crate::ui::settings::DRAW_BUTTONS {
            let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
            card.set_margin_top(8);
            card.set_margin_bottom(8);
            let mouse = gtk::DrawingArea::new();
            mouse.set_content_width(44);
            mouse.set_content_height(64);
            mouse.set_halign(gtk::Align::Center);
            mouse.set_draw_func(move |area, cr, width, height| {
                #[allow(deprecated)]
                let fg = area.style_context().color();
                let fg = (f64::from(fg.red()), f64::from(fg.green()), f64::from(fg.blue()));
                draw_mouse(cr, f64::from(width), f64::from(height), number, fg);
            });
            card.append(&mouse);
            let label = gtk::Label::new(Some(name));
            label.add_css_class("heading");
            card.append(&label);
            let note = gtk::Label::new(Some(match number {
                3 => "Recommended",
                2 => "The wheel button",
                _ => "On the side of some mice",
            }));
            note.add_css_class("caption");
            note.add_css_class(if number == 3 { "accent" } else { "dim-label" });
            note.set_wrap(true);
            note.set_justify(gtk::Justification::Center);
            card.append(&note);
            let toggle = gtk::ToggleButton::new();
            toggle.add_css_class("welcome-card");
            toggle.set_child(Some(&card));
            toggle.set_group(first.as_ref());
            toggle.update_property(&[gtk::accessible::Property::Label(name)]);
            let weak = Rc::downgrade(self);
            toggle.connect_toggled(move |toggle| {
                let Some(welcome) = weak.upgrade() else { return };
                if toggle.is_active() {
                    if let Some(state) = welcome.state() {
                        crate::ui::settings::choose_draw_button(&state, &welcome.window, number);
                    }
                }
            });
            first.get_or_insert(toggle.clone());
            cards.append(&toggle);
            self.button_cards.borrow_mut().push((number, toggle));
        }
        page.append(&cards);
        page
    }

    fn action_page(self: &Rc<Self>) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 16);
        let (heading, _, _) = heading(
            "Pick an action for your first gesture",
            "Every gesture starts from an action. These three are the most used. You can give a gesture to any other action later, from the list.",
        );
        page.append(&heading);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        let mut group: Option<gtk::CheckButton> = None;
        for (index, action) in self.actions.iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.add_css_class("settings-row");
            let check = gtk::CheckButton::new();
            check.set_group(group.as_ref());
            check.set_active(index == self.picked.get());
            let names = gtk::Box::new(gtk::Orientation::Vertical, 2);
            names.set_margin_start(6);
            let name = gtk::Label::new(Some(&action.option.name));
            name.add_css_class("heading");
            name.set_xalign(0.0);
            names.append(&name);
            let category = gtk::Label::new(Some(crate::suggestions::category_of(&action.option).name()));
            category.add_css_class("dim-label");
            category.set_xalign(0.0);
            names.append(&category);
            names.set_hexpand(true);
            row.append(&check);
            row.append(&names);
            let shape_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let suggested = gtk::Label::new(Some("Suggested shape"));
            suggested.add_css_class("caption");
            suggested.add_css_class("dim-label");
            shape_box.append(&suggested);
            let shape = gtk::DrawingArea::new();
            shape.set_content_width(40);
            shape.set_content_height(40);
            shape.set_halign(gtk::Align::Center);
            let points = to_points(&action.shape);
            shape.set_draw_func(move |_, cr, width, height| {
                crate::ui::components::draw_gesture_path(cr, &points, f64::from(width), f64::from(height), None, true);
            });
            shape_box.append(&shape);
            row.append(&shape_box);
            let weak = Rc::downgrade(self);
            check.connect_toggled(move |check| {
                let Some(welcome) = weak.upgrade() else { return };
                if check.is_active() && welcome.picked.get() != index {
                    welcome.picked.set(index);
                    welcome.made.replace(None);
                    welcome.drawing.replace(None);
                }
            });
            group.get_or_insert(check.clone());
            self.action_rows.borrow_mut().push(check.clone());
            // A click anywhere on the row picks it.
            let list_row = gtk::ListBoxRow::new();
            list_row.set_child(Some(&row));
            list_row.set_activatable(true);
            list.append(&list_row);
        }
        {
            let weak = Rc::downgrade(self);
            list.connect_row_activated(move |_, row| {
                let Some(welcome) = weak.upgrade() else { return };
                let check = welcome.action_rows.borrow().get(row.index() as usize).cloned();
                if let Some(check) = check {
                    check.set_active(true);
                }
            });
        }
        page.append(&list);
        if self.actions.is_empty() {
            page.append(&caption_with("Gestos couldn't read its actions. You can give any action a gesture from the list."));
        }
        page
    }

    fn draw_page(self: &Rc<Self>) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 16);
        let (heading, title, text) = heading("", "");
        page.append(&heading);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&framed(&self.draw_area)));
        self.demo.set_valign(gtk::Align::Center);
        overlay.add_overlay(&self.demo);
        page.append(&overlay);
        page.append(&self.draw_caption);
        {
            let weak = Rc::downgrade(self);
            self.draw_area.set_draw_func(move |_, cr, width, height| {
                let Some(welcome) = weak.upgrade() else { return };
                let (w, h) = (f64::from(width), f64::from(height));
                if welcome.is_recording.get() {
                    let points = welcome.points.borrow();
                    if has_drawing(&points) {
                        crate::ui::components::draw_gesture_path(cr, &points, w, h, None, true);
                    }
                } else if let Some(drawing) = welcome.drawing.borrow().as_ref() {
                    crate::ui::components::draw_gesture_path(cr, &drawing.points, w, h, None, true);
                } else if let Some((_, drawing)) = welcome.made.borrow().as_ref() {
                    crate::ui::components::draw_gesture_path(cr, &drawing.points, w, h, None, true);
                }
            });
        }
        // The heading names the action picked, so it's written as the step shows.
        let weak = Rc::downgrade(self);
        self.stack.connect_visible_child_name_notify(move |_| {
            let Some(welcome) = weak.upgrade() else { return };
            let name = welcome.picked().map(|action| action.option.name.clone()).unwrap_or_default();
            title.set_label(&format!("Draw the gesture for \u{201c}{name}\u{201d}"));
            text.set_label(&format!(
                "Hold the {} button anywhere on the screen, draw a shape and let go. The suggested shape works well.",
                button_name(welcome.draw_button())
            ));
        });
        page
    }

    fn test_page(self: &Rc<Self>) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 16);
        let (heading, _, _) = heading(
            "Try your gesture",
            "Draw it anywhere on the screen. Gestos says which gesture it found, and nothing runs while you try.",
        );
        page.append(&heading);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&framed(&self.test_area)));
        self.test_result.add_css_class("welcome-result");
        self.test_result.set_halign(gtk::Align::Center);
        self.test_result.set_valign(gtk::Align::Start);
        self.test_result.set_margin_top(14);
        self.test_result.set_visible(false);
        overlay.add_overlay(&self.test_result);
        page.append(&overlay);
        self.test_note.remove_css_class("dim-label");
        page.append(&self.test_note);
        let weak = Rc::downgrade(self);
        self.test_area.set_draw_func(move |_, cr, width, height| {
            let Some(welcome) = weak.upgrade() else { return };
            let (w, h) = (f64::from(width), f64::from(height));
            if welcome.is_recording.get() {
                let points = welcome.points.borrow();
                if has_drawing(&points) {
                    crate::ui::components::draw_gesture_path(cr, &points, w, h, None, true);
                }
            } else if let Some((drawing, _)) = welcome.tried.borrow().as_ref() {
                crate::ui::components::draw_gesture_path(cr, &drawing.points, w, h, None, true);
            } else if let Some((_, drawing)) = welcome.made.borrow().as_ref() {
                // Faint, until one is tried.
                cr.push_group();
                crate::ui::components::draw_gesture_path(cr, &drawing.points, w, h, None, true);
                let _ = cr.pop_group_to_source();
                let _ = cr.paint_with_alpha(0.3);
            }
        });
        page
    }

    fn footer(self: &Rc<Self>) -> gtk::Box {
        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        footer.set_margin_start(20);
        footer.set_margin_end(20);
        footer.set_margin_top(14);
        footer.set_margin_bottom(14);
        self.dots.add_css_class("dim-label");
        footer.append(&self.dots);
        let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        gap.set_hexpand(true);
        footer.append(&gap);
        self.next.add_css_class("suggested-action");
        for button in [&self.skip, &self.back, &self.another, &self.next] {
            button.add_css_class("pill");
            footer.append(button);
        }
        let weak = Rc::downgrade(self);
        self.skip.connect_clicked(move |_| {
            if let Some(welcome) = weak.upgrade() {
                welcome.window.close();
            }
        });
        let weak = Rc::downgrade(self);
        self.back.connect_clicked(move |_| {
            if let Some(welcome) = weak.upgrade() {
                let at = STEPS.iter().position(|step| *step == welcome.step.get()).unwrap_or(0);
                welcome.show_step(STEPS[at.saturating_sub(1)]);
            }
        });
        let weak = Rc::downgrade(self);
        self.another.connect_clicked(move |_| {
            if let Some(welcome) = weak.upgrade() {
                welcome.made.replace(None);
                welcome.drawing.replace(None);
                welcome.show_step(Step::Action);
            }
        });
        let weak = Rc::downgrade(self);
        self.next.connect_clicked(move |_| {
            if let Some(welcome) = weak.upgrade() {
                welcome.go_on();
            }
        });
        footer
    }

    // --- What it does ---

    /// What the main button does on each step.
    fn go_on(self: &Rc<Self>) {
        match self.step.get() {
            Step::Hello => self.show_step(Step::Button),
            Step::Button => self.show_step(Step::Action),
            Step::Action => self.show_step(Step::Draw),
            Step::Draw => {
                if self.drawing.borrow().is_some() {
                    self.set();
                } else if self.made.borrow().is_some() {
                    self.show_step(Step::Test);
                }
            }
            Step::Test => {
                // The tour of the window follows.
                self.tour.set(true);
                self.window.close();
            }
        }
    }

    /// Keeps the drawing for the action picked, and moves on to trying it.
    fn set(self: &Rc<Self>) {
        let (Some(state), Some(action)) = (self.state(), self.picked().cloned()) else { return };
        let Some(drawing) = self.drawing.borrow_mut().take() else { return };
        match crate::ui::action_details::set_gesture(&state, action.option, drawing.clone()) {
            Ok(name) => {
                self.made.replace(Some((name, drawing)));
                crate::ui::main_window::refresh_gesture_list(&state, None);
                self.show_step(Step::Test);
            }
            Err(why) => {
                self.drawing.replace(Some(drawing));
                self.update();
                self.draw_caption.set_text(&why);
            }
        }
    }

    fn show_step(self: &Rc<Self>, step: Step) {
        self.step.set(step);
        self.stack.set_visible_child_name(step.name());
        let at = STEPS.iter().position(|s| *s == step).unwrap_or(0);
        // The steps after the first screen, which only says what Gestos is.
        self.dots.set_text(&if at == 0 { String::new() } else { format!("Step {} of {}", at, STEPS.len() - 1) });
        self.skip.set_visible(step != Step::Test);
        self.back.set_visible(step != Step::Hello && step != Step::Test);
        self.another.set_visible(step == Step::Test);
        match step {
            Step::Button => {
                let button = self.draw_button();
                let stopped = crate::system::is_stopped_by_user();
                for (number, card) in self.button_cards.borrow().iter() {
                    if *number == button && !stopped && !card.is_active() {
                        card.set_active(true);
                    }
                }
            }
            Step::Action => {
                if let Some(check) = self.action_rows.borrow().get(self.picked.get()) {
                    check.set_active(true);
                }
            }
            Step::Draw => {
                self.demo_shape.replace(self.picked().map(|action| action.shape.clone()).unwrap_or_default());
            }
            Step::Test => {
                self.tried.replace(None);
                self.test_result.set_visible(false);
                let name = self.made.borrow().as_ref().map(|(name, _)| name.clone()).unwrap_or_default();
                self.test_note.set_text(&format!(
                    "From now on, draw it over any window and Gestos runs \u{201c}{name}\u{201d}. All your gestures are in \u{201c}Your Gestures\u{201d}."
                ));
            }
            Step::Hello => {}
        }
        self.follow();
        self.update();
    }

    /// The main button's words and whether it can be pressed, the example, and the caption.
    fn update(&self) {
        let drawn = self.drawing.borrow().is_some();
        let made = self.made.borrow().is_some();
        let (label, sensitive) = match self.step.get() {
            Step::Hello => ("_Get Started", true),
            Step::Button => ("_Continue", true),
            Step::Action => ("_Continue", !self.actions.is_empty()),
            Step::Draw if !drawn && made => ("_Continue", true),
            Step::Draw => ("_Set", drawn),
            Step::Test => ("_Done", true),
        };
        self.next.set_label(label);
        self.next.set_use_underline(true);
        self.next.set_sensitive(sensitive);
        self.window.set_default_widget(Some(&self.next));
        let showing = self.is_recording.get() || drawn || made;
        self.demo.set_visible(!showing);
        if self.step.get() == Step::Draw {
            let similar = self.state().and_then(|state| {
                let drawing = self.drawing.borrow().clone()?;
                let except = self.made_id(&state);
                let state = state.borrow();
                similar_gesture(&state, &drawing, &[], except.as_deref())
            });
            let names = gestos::keyboards::modifier_names();
            self.draw_caption.set_text(&match similar {
                Some(name) => format!("\u{26a0} Very similar to \u{201c}{name}\u{201d}"),
                None if drawn || made => "Draw again to replace it".to_string(),
                None => format!(
                    "To add keys, hold {}, {}, {} or {} while you draw",
                    names.ctrl, names.alt, names.shift, names.super_key
                ),
            });
        }
        self.draw_area.queue_draw();
        self.test_area.queue_draw();
    }

    /// The ID of the gesture made here, which a new drawing isn't compared with.
    fn made_id(&self, state: &Rc<RefCell<AppState>>) -> Option<String> {
        let (name, _) = self.made.borrow().clone()?;
        let state = state.borrow();
        state.config.gestures.iter().find(|gesture| gesture.name == name).map(|gesture| gesture.id.clone())
    }

    /// Takes drawings on the steps that draw, and only there, so gestures run everywhere else.
    fn follow(self: &Rc<Self>) {
        drop(self.listening.take());
        self.is_recording.set(false);
        if !matches!(self.step.get(), Step::Draw | Step::Test) {
            return;
        }
        let redraw: Rc<dyn Fn()> = {
            let weak = Rc::downgrade(self);
            Rc::new(move || {
                if let Some(welcome) = weak.upgrade() {
                    welcome.draw_area.queue_draw();
                    welcome.test_area.queue_draw();
                }
            })
        };
        let start: Rc<dyn Fn(Vec<Point2D>, Modifiers, bool)> = {
            let weak = Rc::downgrade(self);
            Rc::new(move |start, held, on_screen| {
                let Some(welcome) = weak.upgrade() else { return };
                welcome.is_recording.set(true);
                welcome.drawn_on_screen.set(on_screen);
                welcome.held.set(held);
                *welcome.points.borrow_mut() = start;
                welcome.update();
            })
        };
        let finish: Rc<dyn Fn()> = {
            let weak = Rc::downgrade(self);
            Rc::new(move || {
                let Some(welcome) = weak.upgrade() else { return };
                welcome.is_recording.set(false);
                let drawn = std::mem::take(&mut *welcome.points.borrow_mut());
                if has_drawing(&drawn) {
                    let drawing = Drawing { points: drawn, modifiers: welcome.held.get() };
                    match welcome.step.get() {
                        Step::Draw => {
                            welcome.drawing.replace(Some(drawing));
                            welcome.next.grab_focus();
                        }
                        Step::Test => welcome.tried_drawing(drawing),
                        _ => {}
                    }
                }
                welcome.update();
            })
        };
        let listening = listen(
            &self.window,
            self.draw_button(),
            &self.points,
            &self.is_recording,
            &self.drawn_on_screen,
            redraw,
            start,
            finish,
        );
        self.listening.replace(Some(listening));
    }

    /// Which gesture a drawing tried is, as Gestos would find it, without running it.
    fn tried_drawing(&self, drawing: Drawing) {
        let found = self.state().and_then(|state| {
            let state = state.borrow();
            let templates: Vec<(String, Vec<Point2D>)> = state
                .config
                .gestures
                .iter()
                .filter(|gesture| !gesture.is_deleted && gesture.apps.is_empty() && gesture.modifiers == drawing.modifiers)
                .map(|gesture| (gesture.name.clone(), gesture.points.clone()))
                .collect();
            gestos::protractor::match_gesture(&drawing.points, &templates)
        });
        self.test_result.remove_css_class("found");
        self.test_result.remove_css_class("not-found");
        match &found {
            Some(name) => {
                self.test_result.set_text(&format!("\u{2713} Recognized: {name}"));
                self.test_result.add_css_class("found");
            }
            None => {
                self.test_result.set_text("Not recognized. Draw it again as you set it.");
                self.test_result.add_css_class("not-found");
            }
        }
        self.test_result.set_visible(true);
        self.tried.replace(Some((drawing, found)));
    }

    /// Ends it, as it closes: it's seen, and the main window shows, with the tour if it was done.
    fn ended(&self) {
        drop(self.listening.take());
        seen();
        let Some(state) = self.state() else { return };
        let main = state.borrow().window.clone();
        crate::ui::main_window::refresh_gesture_list(&state, None);
        main.present();
        if self.tour.get() {
            crate::ui::tour::start(&state);
        }
    }
}

/// A mouse, seen from above, with the button that draws lit.
fn draw_mouse(cr: &gtk::cairo::Context, width: f64, height: f64, button: i32, fg: (f64, f64, f64)) {
    let (w, h) = ((width - 8.0).min(height * 0.7), height - 4.0);
    let (x, y) = ((width - w) / 2.0, 2.0);
    let r = w / 2.0;
    let accent = (0.21, 0.52, 0.89);
    let split = y + h * 0.4;
    let lit = |cr: &gtk::cairo::Context| {
        cr.set_source_rgba(accent.0, accent.1, accent.2, 0.9);
        let _ = cr.fill();
    };
    // The button lit, under the lines.
    if button == 3 {
        cr.new_sub_path();
        cr.arc(x + r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
        cr.line_to(x + w, split);
        cr.line_to(x + r, split);
        cr.close_path();
        lit(cr);
    }
    // The body: round at both ends.
    cr.new_sub_path();
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 0.0);
    cr.arc(x + r, y + h - r, r, 0.0, std::f64::consts::PI);
    cr.close_path();
    cr.set_source_rgba(fg.0, fg.1, fg.2, 0.8);
    cr.set_line_width(2.0);
    let _ = cr.stroke();
    // The two buttons, split down the middle, over the top.
    cr.set_line_width(1.5);
    cr.move_to(x + r, y);
    cr.line_to(x + r, split);
    cr.move_to(x, split);
    cr.line_to(x + w, split);
    let _ = cr.stroke();
    // The wheel.
    cr.new_sub_path();
    cr.arc(x + r, y + h * 0.15, 3.0, std::f64::consts::PI, 0.0);
    cr.arc(x + r, y + h * 0.27, 3.0, 0.0, std::f64::consts::PI);
    cr.close_path();
    if button == 2 {
        lit(cr);
    } else {
        cr.set_source_rgba(fg.0, fg.1, fg.2, 0.8);
        let _ = cr.stroke();
    }
    // The side buttons, on the left: forward above, back below it.
    for (number, top) in [(9, 0.46), (8, 0.6)] {
        cr.rectangle(x - 4.0, y + h * top, 4.0, h * 0.1);
        if button == number {
            lit(cr);
        } else {
            cr.set_source_rgba(fg.0, fg.1, fg.2, 0.45);
            let _ = cr.fill();
        }
    }
}
