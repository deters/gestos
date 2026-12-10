//! Where tiled windows go, worked out by the GNOME extension's own `tile.js`, run in
//! JavaScriptCore, so that GNOME and macOS tile the same way from one copy of the rules.

use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;

/// The extension's layout rules, as the extension has them.
const TILE_JS: &str = include_str!("../../extension/lib/tile.js");

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Rect { x, y, width, height }
    }

    pub fn size(&self) -> Size {
        Size { width: self.width, height: self.height }
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

type JSContextRef = *mut c_void;
type JSStringRef = *mut c_void;
type JSValueRef = *const c_void;

#[link(name = "JavaScriptCore", kind = "framework")]
extern "C" {
    fn JSGlobalContextCreate(global_class: *mut c_void) -> JSContextRef;
    fn JSGlobalContextRelease(ctx: JSContextRef);
    fn JSStringCreateWithUTF8CString(string: *const c_char) -> JSStringRef;
    fn JSStringRelease(string: JSStringRef);
    fn JSStringGetMaximumUTF8CStringSize(string: JSStringRef) -> usize;
    fn JSStringGetUTF8CString(string: JSStringRef, buffer: *mut c_char, size: usize) -> usize;
    fn JSEvaluateScript(
        ctx: JSContextRef,
        script: JSStringRef,
        this_object: *mut c_void,
        source_url: JSStringRef,
        starting_line: i32,
        exception: *mut JSValueRef,
    ) -> JSValueRef;
    fn JSValueToStringCopy(ctx: JSContextRef, value: JSValueRef, exception: *mut JSValueRef) -> JSStringRef;
}

/// `tile.js` as a plain script: modules can't be run on their own, and it imports nothing, so its
/// `export`s are all that's in the way.
fn as_script(module: &str) -> Result<String, String> {
    if let Some(line) = module.lines().find(|line| line.trim_start().starts_with("import ")) {
        return Err(format!("tile.js imports another file, which the Mac app can't load: {line}"));
    }
    Ok(module
        .lines()
        .map(|line| line.strip_prefix("export ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// A JavaScript context with `tile.js` loaded. It's only used on the thread that made it.
pub struct Layout {
    ctx: JSContextRef,
}

impl Layout {
    pub fn new() -> Result<Self, String> {
        let ctx = unsafe { JSGlobalContextCreate(ptr::null_mut()) };
        if ctx.is_null() {
            return Err("JavaScriptCore didn't start".to_string());
        }
        let layout = Layout { ctx };
        layout.evaluate(&as_script(TILE_JS)?)?;
        Ok(layout)
    }

    /// Runs a script, and gives back what it ends with, as text.
    fn evaluate(&self, script: &str) -> Result<String, String> {
        let source = CString::new(script).map_err(|e| e.to_string())?;
        unsafe {
            let js_source = JSStringCreateWithUTF8CString(source.as_ptr());
            let mut exception: JSValueRef = ptr::null();
            let value = JSEvaluateScript(self.ctx, js_source, ptr::null_mut(), ptr::null_mut(), 1, &mut exception);
            JSStringRelease(js_source);
            if !exception.is_null() {
                return Err(format!("tile.js failed: {}", self.text_of(exception)));
            }
            Ok(self.text_of(value))
        }
    }

    unsafe fn text_of(&self, value: JSValueRef) -> String {
        if value.is_null() {
            return String::new();
        }
        let js_text = JSValueToStringCopy(self.ctx, value, ptr::null_mut());
        if js_text.is_null() {
            return String::new();
        }
        let size = JSStringGetMaximumUTF8CStringSize(js_text);
        let mut buffer = vec![0 as c_char; size.max(1)];
        JSStringGetUTF8CString(js_text, buffer.as_mut_ptr(), buffer.len());
        JSStringRelease(js_text);
        CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned()
    }

    /// Calls a function of `tile.js` with arguments given as JavaScript, and reads its answer.
    fn call<T: for<'de> Deserialize<'de>>(&self, function: &str, arguments: &[String]) -> Result<T, String> {
        let script = format!("JSON.stringify({function}({}))", arguments.join(", "));
        let answer = self.evaluate(&script)?;
        serde_json::from_str(&answer).map_err(|e| format!("{function} answered {answer:?}: {e}"))
    }

    /// Where each window goes, in the same order, or `None` for the ones to minimize. The first
    /// is the one touched last, which keeps its size and place where it can. Those `kept`, by
    /// index, are never minimized.
    pub fn tile_windows(&self, rects: &[Rect], area: Rect, gap: f64, minimums: &[(usize, Size)], kept: &[usize]) -> Vec<Option<Rect>> {
        let minimums = serde_json::to_string(minimums).unwrap_or_else(|_| "[]".to_string());
        let kept = serde_json::to_string(kept).unwrap_or_else(|_| "[]".to_string());
        let arguments = [json(&rects), json(&area), gap.to_string(), format!("new Map({minimums})"), format!("new Set({kept})")];
        self.call("tileWindows", &arguments).unwrap_or_else(|e| {
            eprintln!("gestos: {e}");
            rects.iter().map(|rect| Some(*rect)).collect()
        })
    }

    /// The biggest part of an area that what's taken doesn't cover, as for windows tiled beside
    /// snapped ones.
    pub fn free_area(&self, area: Rect, taken: &[Rect]) -> Rect {
        self.call("freeArea", &[json(&area), json(&taken)]).unwrap_or(area)
    }

    pub fn keep_inside(&self, rect: Rect, bounds: Rect) -> Rect {
        self.call("keepInside", &[json(&rect), json(&bounds)]).unwrap_or(rect)
    }

    pub fn fit_size(&self, size: Size, bounds: Size) -> Size {
        self.call("fitSize", &[json(&size), json(&bounds)]).unwrap_or(size)
    }

    pub fn restore_rect(&self, tile: Rect, previous: Size, pointer_x: f64) -> Rect {
        self.call("restoreRect", &[json(&tile), json(&previous), pointer_x.to_string()]).unwrap_or(tile)
    }

    pub fn is_believable_minimum(&self, size: Size, area: Size) -> bool {
        self.call("isBelievableMinimum", &[json(&size), json(&area)]).unwrap_or(false)
    }

    pub fn has_size(&self, frame: Rect, size: Size) -> bool {
        self.call("hasSize", &[json(&frame), json(&size)]).unwrap_or(false)
    }
}

fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

impl Drop for Layout {
    fn drop(&mut self) {
        unsafe { JSGlobalContextRelease(self.ctx) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TILE_TESTS: &str = include_str!("../../extension/tests/tile.test.js");

    #[test]
    fn leaves_the_room_beside_a_snapped_window() {
        let layout = Layout::new().unwrap();
        let area = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let room = layout.free_area(area, &[Rect::new(0.0, 25.0, 720.0, 875.0)]);
        assert_eq!(room, Rect::new(720.0, 25.0, 720.0, 875.0));
    }

    /// The extension's own tests of `tile.js`, run in JavaScriptCore, so the rules behave on macOS
    /// as they do in GNOME Shell.
    #[test]
    fn passes_the_extensions_tiling_tests() {
        let layout = Layout::new().unwrap();
        let tests: String = TILE_TESTS
            .lines()
            .filter(|line| !line.trim_start().starts_with("import "))
            .collect::<Vec<_>>()
            .join("\n");
        let script = format!(
            "var printed = []; var exitCode = null;\n\
             function print(text) {{ printed.push(String(text)); }}\n\
             function exit(code) {{ exitCode = code; }}\n\
             (function () {{\n{tests}\n}})();\n\
             JSON.stringify({{printed: printed, exitCode: exitCode}})"
        );
        let answer: serde_json::Value = serde_json::from_str(&layout.evaluate(&script).unwrap()).unwrap();
        let printed = answer["printed"].as_array().unwrap();
        assert!(answer["exitCode"] == 0, "tile.test.js failed:\n{printed:#?}");
        assert!(printed.last().unwrap().as_str().unwrap().contains("passed"));
    }

    #[test]
    fn tiles_two_overlapping_windows_side_by_side() {
        let layout = Layout::new().unwrap();
        let area = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let placed = layout.tile_windows(
            &[Rect::new(200.0, 100.0, 400.0, 300.0), Rect::new(400.0, 100.0, 400.0, 300.0)],
            area,
            0.0,
            &[],
            &[],
        );
        assert_eq!(placed, [Some(Rect::new(200.0, 100.0, 400.0, 300.0)), Some(Rect::new(600.0, 100.0, 400.0, 300.0))]);
    }

    #[test]
    fn minimizes_a_window_that_cannot_get_small_enough() {
        let layout = Layout::new().unwrap();
        let placed = layout.tile_windows(
            &[Rect::new(0.0, 0.0, 600.0, 300.0), Rect::new(400.0, 0.0, 600.0, 300.0)],
            Rect::new(0.0, 0.0, 1000.0, 800.0),
            0.0,
            &[(1, Size { width: 500.0, height: 100.0 })],
            &[],
        );
        assert_eq!(placed, [Some(Rect::new(0.0, 0.0, 600.0, 300.0)), None]);
    }

    #[test]
    fn keeps_a_window_of_an_app_never_minimized() {
        let layout = Layout::new().unwrap();
        let placed = layout.tile_windows(
            &[Rect::new(0.0, 0.0, 600.0, 300.0), Rect::new(400.0, 0.0, 600.0, 300.0)],
            Rect::new(0.0, 0.0, 1000.0, 800.0),
            0.0,
            &[(1, Size { width: 500.0, height: 100.0 })],
            &[1],
        );
        assert!(placed.iter().all(Option::is_some), "{placed:?}");
    }

    #[test]
    fn refuses_a_module_that_imports() {
        assert!(as_script("import {x} from './y.js';\nexport function f() {}").is_err());
        assert_eq!(as_script("export function f() {}").unwrap(), "function f() {}");
    }

    #[test]
    fn keeps_a_rect_inside_and_restores_size() {
        let layout = Layout::new().unwrap();
        let work = Rect::new(0.0, 32.0, 1000.0, 768.0);
        assert_eq!(layout.keep_inside(Rect::new(0.0, 0.0, 300.0, 200.0), work), Rect::new(0.0, 32.0, 300.0, 200.0));
        assert_eq!(
            layout.restore_rect(work, Size { width: 300.0, height: 200.0 }, 500.0),
            Rect::new(350.0, 32.0, 300.0, 200.0)
        );
        assert!(layout.has_size(Rect::new(0.0, 0.0, 690.0, 410.0), Size { width: 700.0, height: 419.0 }));
    }
}
