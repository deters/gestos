//! Experimental: a level, such as the volume, adjusted in steps by moving the mouse while a key is
//! held, or by turning the wheel after a gesture asks for it. Shared by Linux and macOS: each
//! reads the mouse its own way, and runs the steps with its own actions.

use serde::{Deserialize, Serialize};

/// What a slider adjusts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SliderTarget {
    Volume,
    Brightness,
}

impl SliderTarget {
    pub const ALL: [SliderTarget; 2] = [SliderTarget::Volume, SliderTarget::Brightness];

    /// As the configuration writes it: `volume` or `brightness`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "volume" => Some(SliderTarget::Volume),
            "brightness" => Some(SliderTarget::Brightness),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            SliderTarget::Volume => "volume",
            SliderTarget::Brightness => "brightness",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SliderTarget::Volume => "Volume",
            SliderTarget::Brightness => "Brightness",
        }
    }
}

/// How long the wheel adjusts a level after a gesture asks it to, if it isn't turned.
pub const WHEEL_SLIDER_FIRST_WAIT: std::time::Duration = std::time::Duration::from_secs(4);
/// How long it goes on adjusting it after the last notch. A click ends it sooner.
pub const WHEEL_SLIDER_IDLE: std::time::Duration = std::time::Duration::from_millis(2500);

/// Whether the wheel adjusts a level now, and until when: it ends once the wheel rests for a
/// moment.
#[derive(Debug, Clone, Default)]
pub struct WheelSliderTimer {
    until: Option<std::time::Instant>,
}

impl WheelSliderTimer {
    pub const fn new() -> Self {
        WheelSliderTimer { until: None }
    }

    pub fn start(&mut self, now: std::time::Instant) {
        self.until = Some(now + WHEEL_SLIDER_FIRST_WAIT);
    }

    /// Whether it's on at `now`.
    pub fn is_on(&self, now: std::time::Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }

    /// The wheel turned, which keeps it on for a while longer.
    pub fn turned(&mut self, now: std::time::Instant) {
        if self.is_on(now) {
            self.until = Some(now + WHEEL_SLIDER_IDLE);
        }
    }

    /// Ends it, saying whether it was on.
    pub fn end(&mut self) -> bool {
        self.until.take().is_some()
    }

    /// Ends it if its time is up, saying whether it just ended.
    pub fn expire(&mut self, now: std::time::Instant) -> bool {
        if self.until.is_some_and(|until| now >= until) {
            self.until = None;
            return true;
        }
        false
    }

    /// How long until it ends by itself, if it's on.
    pub fn time_left(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        self.until.map(|until| until.saturating_duration_since(now))
    }
}

/// Turns movement into whole steps. Up and right go up, down and left go down: the movement is
/// what's gone right less what's gone down, as the screen counts down from the top.
#[derive(Debug, Clone)]
pub struct SliderSteps {
    distance: f64,
    travelled: f64,
}

impl SliderSteps {
    /// One step for every `distance` moved.
    pub fn new(distance: f64) -> Self {
        SliderSteps { distance: distance.max(1.0), travelled: 0.0 }
    }

    /// The steps that moving by `dx` and `dy` makes, up for positive. What's left over counts
    /// towards the next.
    pub fn move_by(&mut self, dx: f64, dy: f64) -> i32 {
        self.add(dx - dy)
    }

    /// The steps that going on by `amount` makes, up for positive.
    pub fn add(&mut self, amount: f64) -> i32 {
        self.travelled += amount;
        let steps = (self.travelled / self.distance).trunc();
        self.travelled -= steps * self.distance;
        steps as i32
    }

    /// Starts again from nothing, as when the key is let go.
    pub fn reset(&mut self) {
        self.travelled = 0.0;
    }
}

/// The keys held for the mouse to adjust a level, as the configuration names them, like `fn`,
/// `capslock` or `ctrl+alt`. All of them must be held. Names nothing is known by are left out.
pub fn parse_keys(text: &str) -> Vec<&'static str> {
    let mut keys = Vec::new();
    for name in text.split('+') {
        let key = match name.trim().to_lowercase().replace([' ', '_', '-'], "").as_str() {
            "fn" | "function" | "globe" => "fn",
            "capslock" | "caps" => "capslock",
            "menu" | "compose" => "menu",
            "ctrl" | "control" => "ctrl",
            "rightctrl" | "rctrl" => "rightctrl",
            "alt" | "option" => "alt",
            "rightalt" | "altgr" | "ralt" => "rightalt",
            "shift" => "shift",
            "rightshift" | "rshift" => "rightshift",
            "super" | "meta" | "command" | "cmd" => "super",
            "rightsuper" | "rsuper" => "rightsuper",
            _ => continue,
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// The evdev codes of the keys, as Linux knows them. Only keys the input service reports qualify,
/// so none that type can be read. Fn is the keyboard's own, which Linux doesn't see.
pub fn linux_key_codes(keys: &[&str]) -> Vec<u16> {
    keys.iter()
        .filter_map(|key| match *key {
            "capslock" => Some(58),
            "menu" => Some(127),
            "ctrl" => Some(29),
            "rightctrl" => Some(97),
            "alt" => Some(56),
            "rightalt" => Some(100),
            "shift" => Some(42),
            "rightshift" => Some(54),
            "super" => Some(125),
            "rightsuper" => Some(126),
            _ => None,
        })
        .collect()
}

/// The key Linux uses when the configuration names none: Caps Lock, as nothing uses it held, and
/// it changes no shortcut, so that the volume and brightness keys still work while it's held.
pub const LINUX_DEFAULT_KEY: &str = "capslock";
/// The key macOS uses when the configuration names none: Fn, or 🌐, which does nothing held.
pub const MAC_DEFAULT_KEY: &str = "fn";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_survive_being_written_and_read_back() {
        for target in SliderTarget::ALL {
            assert_eq!(SliderTarget::parse(target.key()), Some(target));
        }
        assert_eq!(SliderTarget::parse(" Volume "), Some(SliderTarget::Volume));
        assert_eq!(SliderTarget::parse("bass"), None);
    }

    #[test]
    fn movement_makes_whole_steps_and_keeps_the_rest() {
        let mut steps = SliderSteps::new(50.0);
        assert_eq!(steps.move_by(30.0, 0.0), 0);
        assert_eq!(steps.move_by(30.0, 0.0), 1);
        // 10 left over, and 90 more up.
        assert_eq!(steps.move_by(0.0, -90.0), 2);
        assert_eq!(steps.move_by(-100.0, 0.0), -2);
    }

    #[test]
    fn down_and_left_go_down() {
        let mut steps = SliderSteps::new(10.0);
        assert_eq!(steps.move_by(0.0, 25.0), -2);
        steps.reset();
        assert_eq!(steps.move_by(-5.0, 0.0), 0);
        assert_eq!(steps.move_by(-5.0, 0.0), -1);
    }

    #[test]
    fn going_back_undoes_what_was_left_over() {
        let mut steps = SliderSteps::new(10.0);
        assert_eq!(steps.add(6.0), 0);
        assert_eq!(steps.add(-6.0), 0);
        assert_eq!(steps.add(9.0), 0);
    }

    #[test]
    fn the_wheel_adjusts_until_it_rests() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let mut timer = WheelSliderTimer::default();
        assert!(!timer.is_on(start));
        timer.start(start);
        assert!(timer.is_on(start + Duration::from_secs(3)));
        timer.turned(start + Duration::from_secs(3));
        assert!(timer.is_on(start + Duration::from_secs(5)));
        assert!(!timer.expire(start + Duration::from_secs(5)));
        assert!(timer.expire(start + Duration::from_secs(6)));
        assert!(!timer.is_on(start + Duration::from_secs(6)));
        // Turning it after it ended doesn't start it again.
        timer.turned(start + Duration::from_secs(7));
        assert!(!timer.is_on(start + Duration::from_secs(7)));
    }

    #[test]
    fn a_click_ends_the_wheel_slider() {
        let now = std::time::Instant::now();
        let mut timer = WheelSliderTimer::default();
        assert!(!timer.end());
        timer.start(now);
        assert!(timer.end());
        assert!(!timer.is_on(now));
        assert_eq!(timer.time_left(now), None);
    }

    #[test]
    fn keys_are_read_by_their_names() {
        assert_eq!(parse_keys("fn"), ["fn"]);
        assert_eq!(parse_keys("Caps Lock"), ["capslock"]);
        assert_eq!(parse_keys("ctrl+option+nonsense+ctrl"), ["ctrl", "alt"]);
        assert!(parse_keys("").is_empty());
        assert_eq!(linux_key_codes(&parse_keys("capslock")), [58]);
        assert_eq!(linux_key_codes(&parse_keys("fn+menu")), [127]);
    }

    #[test]
    fn linux_only_asks_for_keys_the_input_service_reports() {
        let all = parse_keys("capslock+menu+ctrl+rightctrl+alt+rightalt+shift+rightshift+super+rightsuper");
        for code in linux_key_codes(&all) {
            assert!(crate::modifiers::MODIFIER_KEYS.contains(&code));
        }
    }
}
