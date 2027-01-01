//! "Your Gestures" while there are none, as the design "Three arrows" has it, drawn as a pencil
//! sketch and still: the page says only that there are none yet, and three hand-drawn arrows, each
//! on its own, point to the sidebar's places with a short note: where gestures are listed, the
//! actions' categories, where a gesture is made, and Settings, for the button and the rest. As on
//! macOS, in `macos/Sources/EmptyGestures.swift`.

use gtk::prelude::*;
use gtk4 as gtk;
use pangocairo::pango;

/// The notes, in the order of the places they point to.
const NOTES: [&str; 3] = [
    "your gestures will be listed here",
    "pick an action and draw its gesture",
    "choose the mouse button and more",
];

/// The rows each arrow points to: the row of every gesture, the actions' rows, and Settings. Their
/// places are asked for each time the arrows are drawn, as the sidebar scrolls and the window
/// changes size.
pub struct Targets {
    pub gestures: Option<gtk::Widget>,
    pub actions: Vec<gtk::Widget>,
    pub settings: Option<gtk::Widget>,
}

/// One arrow: its note, where the line leaves the note, the two pulls of its curve, and its tip at
/// the page's left edge, beside the row it points to.
struct Arrow {
    note: &'static str,
    note_at: (f64, f64),
    from: (f64, f64),
    pull1: (f64, f64),
    pull2: (f64, f64),
    tip: (f64, f64),
}

impl Arrow {
    fn point(&self, t: f64) -> (f64, f64) {
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        (
            a * self.from.0 + b * self.pull1.0 + c * self.pull2.0 + d * self.tip.0,
            a * self.from.1 + b * self.pull1.1 + c * self.pull2.1 + d * self.tip.1,
        )
    }
}

/// The area the arrows are drawn on, over the page, letting clicks through to it.
pub fn area(targets: impl Fn() -> Targets + 'static) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_can_target(false);
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_accessible_role(gtk::AccessibleRole::Img);
    area.update_property(&[gtk::accessible::Property::Label(
        "No gestures yet. In the sidebar, Your Gestures lists your gestures, the actions' categories are where you pick an action and draw its gesture, and Settings has the mouse button and more.",
    )]);
    area.set_draw_func(move |area, cr, width, height| {
        #[allow(deprecated)]
        let fg = area.style_context().color();
        let pencil = (f64::from(fg.red()), f64::from(fg.green()), f64::from(fg.blue()));
        let targets = targets();
        let middle = |widgets: &[gtk::Widget]| -> Option<f64> {
            // The actions' rows that are in sight, as the sidebar scrolls.
            let ys: Vec<f64> = widgets.iter().filter_map(|row| row_y(row, area)).filter(|y| *y > 0.0 && *y < f64::from(height)).collect();
            (!ys.is_empty()).then(|| ys.iter().sum::<f64>() / ys.len() as f64)
        };
        let ys = [
            targets.gestures.as_ref().and_then(|row| row_y(row, area)),
            middle(&targets.actions),
            targets.settings.as_ref().and_then(|row| row_y(row, area)),
        ];
        let arrows = arrows(f64::from(width), f64::from(height), ys);
        for arrow in &arrows {
            sketch(cr, area, arrow, pencil);
        }
        // The one line the page says, between the second note and the third, where nothing else is.
        let layout = area.create_pango_layout(Some("No Gestures Yet"));
        let mut font = pango::FontDescription::from_string("Sans Bold 18");
        if let Some(family) = area.pango_context().font_description().and_then(|d| d.family()) {
            font.set_family(&family);
        }
        layout.set_font_description(Some(&font));
        let (text_w, text_h) = layout.pixel_size();
        let y = (arrows[1].note_at.1 + arrows[2].note_at.1) / 2.0;
        cr.set_source_rgba(pencil.0, pencil.1, pencil.2, 0.55);
        cr.move_to((f64::from(width) - f64::from(text_w)) / 2.0, y - f64::from(text_h) / 2.0);
        pangocairo::functions::show_layout(cr, &layout);
    });
    area
}

/// Where a row's middle is, up and down, in the area.
fn row_y(row: &gtk::Widget, area: &gtk::DrawingArea) -> Option<f64> {
    let height = f64::from(row.height());
    row.compute_point(area, &gtk::graphene::Point::new(0.0, (height / 2.0) as f32))
        .map(|point| f64::from(point.y()))
}

/// The notes to the right of the places: under "Your Gestures", under the actions, above Settings.
/// A place out of sight, such as Settings scrolled away, is pointed to at the page's edge.
fn arrows(width: f64, height: f64, ys: [Option<f64>; 3]) -> [Arrow; 3] {
    let fallback = [0.08, 0.4, 0.95];
    let below = [110.0, 66.0, -68.0];
    let x = (width * 0.28).clamp(120.0, 280.0);
    std::array::from_fn(|index| {
        let y = ys[index].unwrap_or(height * fallback[index]);
        let tip_y = y.clamp(12.0, height - 12.0);
        let note_y = (tip_y + below[index]).clamp(30.0, height - 24.0);
        let from = (x - 12.0, note_y);
        let tip = (12.0, tip_y);
        let run = from.0 - tip.0;
        Arrow {
            note: NOTES[index],
            note_at: (x, note_y),
            from,
            pull1: (from.0 - run * 0.3, from.1),
            // The line comes in to the tip from the note's side, under the search at the top.
            pull2: (tip.0 + run * 0.2, tip.1 + (from.1 - tip.1) * 0.35),
            tip,
        }
    })
}

/// A pencil line: the curve gone over twice, the second time a little off, and lighter, as a hand
/// does; the arrowhead in two short strokes; the note in a handwriting font where there's one.
fn sketch(cr: &gtk::cairo::Context, area: &gtk::DrawingArea, arrow: &Arrow, pencil: (f64, f64, f64)) {
    let steps = 60;
    cr.set_line_cap(gtk::cairo::LineCap::Round);
    cr.set_line_join(gtk::cairo::LineJoin::Round);
    for pass in 0..2 {
        for step in 0..=steps {
            let t = f64::from(step) / f64::from(steps);
            let (mut x, mut y) = arrow.point(t);
            if pass == 1 {
                // A small, even sway along the line, the same every time it's drawn.
                x += 0.9 * (t * 9.0 + 1.3).sin();
                y += 1.1 * (t * 7.0 + 0.4).sin();
            }
            if step == 0 {
                cr.move_to(x, y);
            } else {
                cr.line_to(x, y);
            }
        }
        cr.set_source_rgba(pencil.0, pencil.1, pencil.2, if pass == 0 { 0.8 } else { 0.38 });
        cr.set_line_width(if pass == 0 { 1.7 } else { 1.1 });
        let _ = cr.stroke();
    }
    let (end_x, end_y) = arrow.tip;
    let before = arrow.point(0.96);
    let angle = (end_y - before.1).atan2(end_x - before.0);
    for (side, length) in [(-0.5_f64, 14.0_f64), (0.55, 12.5)] {
        cr.move_to(end_x - length * (angle + side).cos(), end_y - length * (angle + side).sin());
        cr.curve_to(
            end_x - length * 0.4 * (angle + side * 0.6).cos(),
            end_y - length * 0.4 * (angle + side * 0.6).sin(),
            end_x - length * 0.2 * (angle + side * 0.3).cos(),
            end_y - length * 0.2 * (angle + side * 0.3).sin(),
            end_x + 1.0,
            end_y,
        );
        cr.set_source_rgba(pencil.0, pencil.1, pencil.2, 0.8);
        cr.set_line_width(1.7);
        let _ = cr.stroke();
    }
    let layout = area.create_pango_layout(Some(arrow.note));
    layout.set_font_description(Some(&pango::FontDescription::from_string(
        "Caveat, Kalam, Patrick Hand, Comic Neue, Comic Sans MS, Sans Italic 17",
    )));
    let (_, text_h) = layout.pixel_size();
    cr.set_source_rgba(pencil.0, pencil.1, pencil.2, 0.85);
    cr.move_to(arrow.note_at.0, arrow.note_at.1 - f64::from(text_h) / 2.0);
    pangocairo::functions::show_layout(cr, &layout);
}
