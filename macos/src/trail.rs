//! The path of a gesture, drawn over every screen while it's drawn, in a window that lets the
//! mouse through.

use objc2::rc::Retained;
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSLineCapStyle, NSLineJoinStyle, NSScreen,
    NSScreenSaverWindowLevel, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use std::cell::RefCell;

const LINE_WIDTH: f64 = 4.0;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGDisplayHideCursor(display: u32) -> i32;
    fn CGDisplayShowCursor(display: u32) -> i32;
    fn CGSMainConnectionID() -> i32;
    // Private: macOS only lets the app in front hide the pointer, unless its connection to the
    // window server says otherwise, as Cursorcerer's does. It's about Gestos's connection only.
    fn CGSSetConnectionProperty(connection: i32, target: i32, key: *const std::ffi::c_void, value: *const std::ffi::c_void) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: *const std::ffi::c_void;
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    /// Fills a rectangle in the view being drawn with the given compositing operation.
    fn NSRectFillUsingOperation(rect: NSRect, operation: usize);
}

/// The compositing operation that makes what it fills transparent.
const COMPOSITE_CLEAR: usize = 0;

/// Lets Gestos hide the pointer while another app is in front, as gestures are drawn over it.
fn allow_hiding_pointer() {
    static ALLOWED: std::sync::Once = std::sync::Once::new();
    ALLOWED.call_once(|| unsafe {
        let key = objc2_foundation::NSString::from_str("SetsCursorInBackground");
        let key = objc2::rc::Retained::as_ptr(&key) as *const std::ffi::c_void;
        let connection = CGSMainConnectionID();
        CGSSetConnectionProperty(connection, connection, key, kCFBooleanTrue);
    });
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and TrailView doesn't implement Drop.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "GestosTrailView"]
    #[ivars = RefCell<Vec<NSPoint>>]
    struct TrailView;

    impl TrailView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            // Only the part that changed is drawn again, and it's cleared first, so the path isn't
            // drawn over itself there and made darker.
            unsafe { NSRectFillUsingOperation(dirty, COMPOSITE_CLEAR) };
            let points = self.ivars().borrow();
            let Some(first) = points.first() else { return };
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(*first);
            for point in points.iter().skip(1) {
                path.lineToPoint(*point);
            }
            path.setLineWidth(LINE_WIDTH);
            path.setLineCapStyle(NSLineCapStyle::Round);
            path.setLineJoinStyle(NSLineJoinStyle::Round);
            NSColor::controlAccentColor().colorWithAlphaComponent(0.8).setStroke();
            path.stroke();
        }
    }
);

/// Where a piece of the path from one point to the next is drawn, with room for the line's width
/// and its round ends, in whole points.
fn piece_bounds(from: NSPoint, to: NSPoint) -> NSRect {
    let margin = LINE_WIDTH + 2.0;
    let (left, bottom) = ((from.x.min(to.x) - margin).floor(), (from.y.min(to.y) - margin).floor());
    let (right, top) = ((from.x.max(to.x) + margin).ceil(), (from.y.max(to.y) + margin).ceil());
    NSRect::new(NSPoint::new(left, bottom), NSSize::new(right - left, top - bottom))
}

pub struct Trail {
    window: Retained<NSWindow>,
    view: Retained<TrailView>,
    /// The window's frame, as AppKit counts, from the bottom left of the main screen.
    frame: NSRect,
    main_height: f64,
    pub shown: bool,
    /// Whether the pointer is hidden, while a drawing moves, so only its trail is seen.
    pointer_hidden: bool,
    /// Whether the drawing is the trackpad's, where the pointer stays put while the trail moves
    /// away from it, and is hidden. With the mouse, it's where the trail ends, and stays.
    hides_pointer: bool,
}

/// All the screens together, and the main screen's height, which turns the top-left points of
/// mouse events into AppKit's.
fn screens(mtm: MainThreadMarker) -> (NSRect, f64) {
    let screens = NSScreen::screens(mtm);
    let mut frames = screens.iter().map(|screen| screen.frame());
    let Some(main) = frames.next() else { return (NSRect::ZERO, 0.0) };
    let (mut left, mut bottom) = (main.origin.x, main.origin.y);
    let (mut right, mut top) = (left + main.size.width, bottom + main.size.height);
    for frame in frames {
        left = left.min(frame.origin.x);
        bottom = bottom.min(frame.origin.y);
        right = right.max(frame.origin.x + frame.size.width);
        top = top.max(frame.origin.y + frame.size.height);
    }
    (NSRect::new(NSPoint::new(left, bottom), NSSize::new(right - left, top - bottom)), main.size.height)
}

impl Trail {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let (frame, main_height) = screens(mtm);
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setIgnoresMouseEvents(true);
        window.setLevel(NSScreenSaverWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        let view = TrailView::alloc(mtm).set_ivars(RefCell::new(Vec::new()));
        let view: Retained<TrailView> = unsafe { msg_send![super(view), initWithFrame: frame] };
        window.setContentView(Some(&view));
        Trail { window, view, frame, main_height, shown: false, pointer_hidden: false, hides_pointer: false }
    }

    /// A point of a mouse event, from the top left of the main screen, in the view.
    fn in_view(&self, x: f64, y: f64) -> NSPoint {
        NSPoint::new(x - self.frame.origin.x, self.main_height - y - self.frame.origin.y)
    }

    /// Starts a path. The window is fitted to the screens first, as they may have changed.
    pub fn start(&mut self, mtm: MainThreadMarker, x: f64, y: f64, hides_pointer: bool) {
        self.hides_pointer = hides_pointer;
        let (frame, main_height) = screens(mtm);
        if frame != self.frame {
            self.frame = frame;
            self.main_height = main_height;
            self.window.setFrame_display(frame, false);
        }
        let point = self.in_view(x, y);
        *self.view.ivars().borrow_mut() = vec![point];
        self.view.setNeedsDisplay(true);
        self.window.orderFrontRegardless();
        self.shown = true;
    }

    pub fn add(&mut self, x: f64, y: f64) {
        if !self.shown {
            return;
        }
        // Hidden once the drawing moves, so a plain click doesn't make it flicker.
        if self.hides_pointer && !self.pointer_hidden {
            allow_hiding_pointer();
            unsafe { CGDisplayHideCursor(0) };
            self.pointer_hidden = true;
        }
        let point = self.in_view(x, y);
        let last = {
            let mut points = self.view.ivars().borrow_mut();
            let last = points.last().copied().unwrap_or(point);
            points.push(point);
            last
        };
        // Only around the new piece of the path: the window covers every screen, and drawing all
        // of it again for each point the mouse moves costs far more.
        let changed = piece_bounds(last, point);
        let _: () = unsafe { msg_send![&*self.view, setNeedsDisplayInRect: changed] };
    }

    pub fn hide(&mut self) {
        if self.pointer_hidden {
            unsafe { CGDisplayShowCursor(0) };
            self.pointer_hidden = false;
        }
        self.view.ivars().borrow_mut().clear();
        self.window.orderOut(None);
        self.shown = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_piece_of_the_path_is_drawn_in_its_own_room() {
        let room = piece_bounds(NSPoint::new(100.5, 40.0), NSPoint::new(90.0, 60.2));
        // The line's width and its round end fit, on every side.
        assert_eq!(room, NSRect::new(NSPoint::new(84.0, 34.0), NSSize::new(23.0, 33.0)));
    }
}
