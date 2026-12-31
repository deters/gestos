//! The daemon's end of the connection to the `gestos-input` service.

use crate::input_protocol::Request;
use crate::key_steps::{CopyWait, KeyStep};
use crate::modifiers::HeldKeys;
use crate::keys::{name_to_keycode, parse_key_combo_on};
use crate::uinput::trigger_button_code;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const HELD_REPLY_TIMEOUT: Duration = Duration::from_millis(200);
// How long each typed key is held, and the pause before the next one. Apps miss keys that come
// faster than they read them.
const TYPED_KEY_HOLD: Duration = Duration::from_millis(8);
const TYPED_KEY_GAP: Duration = Duration::from_millis(8);

#[derive(Clone)]
pub struct InputClient {
    writer: Arc<Mutex<UnixStream>>,
    held: Arc<(Mutex<Option<HeldKeys>>, Condvar)>,
}

impl InputClient {
    /// Connects, returning the client and the stream to read the service's events from.
    pub fn connect(path: &str) -> std::io::Result<(Self, UnixStream)> {
        let stream = UnixStream::connect(path)?;
        let reader = stream.try_clone()?;
        Ok((Self::new(stream), reader))
    }

    fn new(writer: UnixStream) -> Self {
        InputClient {
            writer: Arc::new(Mutex::new(writer)),
            held: Arc::default(),
        }
    }

    /// A lost service is noticed by whoever reads its events, so writes needn't report it.
    pub fn send(&self, request: &Request) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writer.write_all(request.encode().as_bytes());
    }

    fn key(&self, code: u16, pressed: bool) {
        self.send(&Request::Key { code, pressed });
    }

    /// Passes on the service's answer to `held`.
    pub fn answer_held(&self, held: HeldKeys) {
        let (slot, arrived) = &*self.held;
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(held);
        arrived.notify_all();
    }

    /// Which modifier keys are down. Without an answer in time, none are, so nothing waits forever.
    pub fn held(&self) -> HeldKeys {
        let (slot, arrived) = &*self.held;
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.send(&Request::QueryHeld);
        let deadline = Instant::now() + HELD_REPLY_TIMEOUT;
        let mut answer = slot.lock().unwrap_or_else(|e| e.into_inner());
        while answer.is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            answer = arrived
                .wait_timeout(answer, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        answer.take().unwrap_or_default()
    }

    pub fn click(&self, button: i32) {
        let code = trigger_button_code(button).unwrap_or(button as u16);
        self.key(code, true);
        std::thread::sleep(Duration::from_millis(50));
        self.key(code, false);
    }

    pub fn keypress_string(&self, keys: &str) {
        let layout = crate::keymap::current_layout_keys();
        let codes = match parse_key_combo_on(keys, layout.as_deref()) {
            Ok(codes) => codes,
            Err(unknown) => {
                eprintln!("gestos: Ignoring shortcut '{}': unknown key '{}'", keys, unknown);
                return;
            }
        };

        // Press all keys in sequence
        for &code in &codes {
            self.key(code, true);
            std::thread::sleep(Duration::from_millis(10));
        }

        std::thread::sleep(Duration::from_millis(50));

        // Release in reverse order
        for &code in codes.iter().rev() {
            self.key(code, false);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Types text with the keys the layout has for each character, Shift and AltGr included, and
    /// its dead keys for accents. A character the layout can't type is skipped, so the rest still
    /// comes out.
    pub fn type_text(&self, text: &str) {
        let layout = crate::keymap::current_layout_keys();
        for c in text.chars() {
            let Some(keys) = layout
                .as_deref()
                .and_then(|layout| layout.keys_for_char(c))
                .or_else(|| us_char_key(c).map(|key| vec![key]))
            else {
                eprintln!("gestos: Can't type '{}' on this keyboard layout", c);
                continue;
            };
            for (key, shift, altgr) in keys {
                self.type_key(key, shift, altgr);
            }
        }
    }

    fn type_key(&self, key: u16, shift: bool, altgr: bool) {
        let mut codes = Vec::new();
        if shift {
            codes.push(evdev::KeyCode::KEY_LEFTSHIFT.0);
        }
        if altgr {
            codes.push(evdev::KeyCode::KEY_RIGHTALT.0);
        }
        codes.push(key);
        for &code in &codes {
            self.key(code, true);
        }
        std::thread::sleep(TYPED_KEY_HOLD);
        for &code in codes.iter().rev() {
            self.key(code, false);
        }
        std::thread::sleep(TYPED_KEY_GAP);
    }

    /// Runs a custom action's steps in order, with `does` for those that only the desktop can do.
    /// One that can't be done stops the steps after it, as they may count on what it does.
    pub fn run_steps(&self, steps: &[KeyStep], does: &StepRunner) {
        let copies = crate::key_steps::copies_for_commands(steps);
        let mut just_copied = CopyWait::Nothing;
        let mut printed = None;
        for (i, step) in steps.iter().enumerate() {
            match step {
                KeyStep::Press(keys) if copies.contains(&i) => {
                    if !(does.clear_copied)() {
                        return;
                    }
                    self.keypress_string(keys);
                    just_copied = CopyWait::Anything;
                }
                KeyStep::Press(keys) => self.keypress_string(keys),
                KeyStep::Copy(kind) => {
                    let Some(keys) = (does.copy_keys)() else { return };
                    if !(does.clear_copied)() {
                        return;
                    }
                    self.keypress_string(&keys);
                    just_copied = CopyWait::Kind(*kind);
                }
                KeyStep::Type(text) if text.variables => {
                    let after_copy = std::mem::replace(&mut just_copied, CopyWait::Nothing);
                    let Some(filled) = (does.fill)(text, after_copy, printed.as_deref().unwrap_or_default()) else {
                        return;
                    };
                    self.type_text(&filled);
                }
                KeyStep::Type(text) => self.type_text(text),
                KeyStep::Wait(millis) => {
                    std::thread::sleep(Duration::from_millis(u64::from(*millis)));
                }
                KeyStep::Open(app) => {
                    if !(does.open_app)(app) {
                        return;
                    }
                }
                KeyStep::Run(command) => {
                    printed = (does.run)(command, std::mem::replace(&mut just_copied, CopyWait::Nothing));
                    if printed.is_none() {
                        return;
                    }
                }
                // A command that printed nothing has nothing to show.
                KeyStep::Show(seconds) => {
                    if let Some(text) = printed.clone().filter(|text| !text.is_empty()) {
                        (does.show)(text, *seconds);
                    }
                }
                // Only macOS runs AppleScript, so the steps after it, which may count on it, stop.
                KeyStep::AppleScript(_) => {
                    eprintln!("gestos: An AppleScript step only works on macOS.");
                    return;
                }
                KeyStep::Paste => {
                    let after_copy = std::mem::replace(&mut just_copied, CopyWait::Nothing);
                    if !(does.wait_for_copy)(after_copy) {
                        return;
                    }
                    let Some(keys) = (does.paste_keys)() else { return };
                    self.keypress_string(&keys);
                    std::thread::sleep(PASTE_TIME);
                }
                KeyStep::Action(action) => {
                    if !(does.do_action)(action) {
                        return;
                    }
                }
            }
        }
    }
}

/// Where a character is on a US layout, for when the layout in use can't be read.
fn us_char_key(c: char) -> Option<(u16, bool, bool)> {
    let name = match c {
        ' ' => "space".to_string(),
        '\n' => "Return".to_string(),
        '\t' => "Tab".to_string(),
        c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase().to_string(),
        _ => return None,
    };
    Some((name_to_keycode(&name)?, c.is_ascii_uppercase(), false))
}

/// How long an app gets to read what's copied once it's told to paste, before a step after that can
/// copy something else.
const PASTE_TIME: Duration = Duration::from_millis(200);

/// What steps need the desktop for.
pub struct StepRunner<'a> {
    /// Opens an app or brings it to the front, and says whether it then has focus. If it doesn't,
    /// the steps after it would go to some other window.
    pub open_app: &'a dyn Fn(&str) -> bool,
    /// Runs a command and gives what it printed, or nothing if it failed. It's also told what a
    /// copy just made for it copies, which it then waits for.
    pub run: &'a dyn Fn(&crate::command_variables::ShellCommand, CopyWait) -> Option<String>,
    /// Shows what the command before a show step printed, for its seconds.
    pub show: &'a dyn Fn(String, u32),
    /// Text to type with its variables filled in, from what a copy just made for it copies and what
    /// the command before it printed, or nothing if it can't.
    pub fill: &'a dyn Fn(&crate::command_variables::TypedText, CopyWait, &str) -> Option<String>,
    /// Clears what was copied before a copy, and says whether it could.
    pub clear_copied: &'a dyn Fn() -> bool,
    /// The keys that copy in the app in use, if they're known.
    pub copy_keys: &'a dyn Fn() -> Option<String>,
    /// The keys that paste in the app in use, if they're known.
    pub paste_keys: &'a dyn Fn() -> Option<String>,
    /// Waits for what a copy just made copies, and says whether there's something to paste.
    pub wait_for_copy: &'a dyn Fn(CopyWait) -> bool,
    /// Does one of Gestos's actions, written as a gesture's is, and says whether it could.
    pub do_action: &'a dyn Fn(&str) -> bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_variables::ShellCommand;
    use crate::input_protocol::LineBuffer;
    use std::io::Read;

    fn client() -> (InputClient, UnixStream) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        (InputClient::new(ours), theirs)
    }

    fn received(stream: &mut UnixStream, count: usize) -> Vec<Request> {
        let mut buffer = LineBuffer::default();
        let mut requests = Vec::new();
        let mut bytes = [0u8; 256];
        while requests.len() < count {
            let length = stream.read(&mut bytes).unwrap();
            buffer.push(&bytes[..length]);
            while let Some(line) = buffer.next_line() {
                requests.push(Request::decode(&line).unwrap());
            }
        }
        requests
    }

    #[test]
    fn a_click_presses_and_releases_the_button() {
        let (client, mut service) = client();
        client.click(3);
        assert_eq!(
            received(&mut service, 2),
            [
                Request::Key { code: 0x111, pressed: true },
                Request::Key { code: 0x111, pressed: false }
            ]
        );
    }

    #[test]
    fn a_shortcut_is_released_in_reverse_order() {
        let (client, mut service) = client();
        client.keypress_string("Control_L+F1");
        let requests = received(&mut service, 4);
        let Request::Key { code: first, pressed: true } = requests[0] else {
            panic!("{requests:?}");
        };
        assert_eq!(requests[3], Request::Key { code: first, pressed: false });
    }

    #[test]
    fn steps_press_type_and_wait_in_order() {
        let (client, mut service) = client();
        let started = Instant::now();
        client.run_steps(
            &[
                KeyStep::Wait(30),
                KeyStep::Type("A".into()),
                KeyStep::Press("F1".to_string()),
            ],
            &StepRunner {
                open_app: &|_| true,
                run: &|_, _| Some(String::new()),
                show: &|_, _| {},
                fill: &|_, _, _| None,
                clear_copied: &|| true,
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|_| true,
                do_action: &|_| true,
            },
        );
        assert!(started.elapsed() >= Duration::from_millis(30));
        let requests = received(&mut service, 6);
        let Request::Key { code: shift, pressed: true } = requests[0] else {
            panic!("{requests:?}");
        };
        let Request::Key { code: a, pressed: true } = requests[1] else {
            panic!("{requests:?}");
        };
        assert_eq!(requests[2], Request::Key { code: a, pressed: false });
        assert_eq!(requests[3], Request::Key { code: shift, pressed: false });
        assert_eq!(requests[4], Request::Key { code: evdev::KeyCode::KEY_F1.0, pressed: true });
    }

    #[test]
    fn steps_after_an_app_that_doesnt_come_up_are_left_out() {
        let (client, mut service) = client();
        let opened = std::cell::RefCell::new(Vec::new());
        client.run_steps(
            &[
                KeyStep::Open("org.example.Missing".to_string()),
                KeyStep::Press("F1".to_string()),
            ],
            &StepRunner {
                open_app: &|app| {
                opened.borrow_mut().push(app.to_string());
                false
            },
                run: &|_, _| Some(String::new()),
                show: &|_, _| {},
                fill: &|_, _, _| None,
                clear_copied: &|| true,
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|_| true,
                do_action: &|_| true,
            },
        );
        assert_eq!(*opened.borrow(), ["org.example.Missing"]);
        client.send(&Request::QueryHeld);
        assert_eq!(received(&mut service, 1), [Request::QueryHeld]);
    }

    #[test]
    fn a_show_step_shows_what_the_command_before_it_printed() {
        let (client, _service) = client();
        let shown = std::cell::RefCell::new(Vec::new());
        client.run_steps(
            &[
                KeyStep::Show(3),
                KeyStep::Run("date".into()),
                KeyStep::Wait(0),
                KeyStep::Show(5),
                KeyStep::Run("true".into()),
                KeyStep::Show(5),
            ],
            &StepRunner {
                open_app: &|_| true,
                run: &|command, _| Some(if command.text == "date" { "Today".to_string() } else { String::new() }),
                show: &|text, seconds| shown.borrow_mut().push((text, seconds)),
                fill: &|_, _, _| None,
                clear_copied: &|| true,
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|_| true,
                do_action: &|_| true,
            },
        );
        // Not before any command, nor after one that printed nothing.
        assert_eq!(*shown.borrow(), [("Today".to_string(), 5)]);
    }

    #[test]
    fn steps_after_a_command_that_fails_are_left_out() {
        let (client, mut service) = client();
        let ran = std::cell::RefCell::new(Vec::new());
        client.run_steps(
            &[KeyStep::Run("false".into()), KeyStep::Press("F1".to_string())],
            &StepRunner {
                open_app: &|_| true,
                run: &|command, _| {
                ran.borrow_mut().push(command.text.clone());
                None
            },
                show: &|_, _| {},
                fill: &|_, _, _| None,
                clear_copied: &|| true,
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|_| true,
                do_action: &|_| true,
            },
        );
        assert_eq!(*ran.borrow(), ["false"]);
        client.send(&Request::QueryHeld);
        assert_eq!(received(&mut service, 1), [Request::QueryHeld]);
    }

    #[test]
    fn a_paste_waits_for_the_copy_and_an_action_that_fails_stops_the_steps() {
        let (client, mut service) = client();
        let waited = std::cell::RefCell::new(Vec::new());
        let done = std::cell::RefCell::new(Vec::new());
        client.run_steps(
            &[
                KeyStep::Copy(crate::key_steps::CopyKind::Text),
                KeyStep::Paste,
                KeyStep::Paste,
                KeyStep::Action("lock-screen".to_string()),
                KeyStep::Action("missing".to_string()),
                KeyStep::Press("F1".to_string()),
            ],
            &StepRunner {
                open_app: &|_| true,
                run: &|_, _| None,
                show: &|_, _| {},
                fill: &|_, _, _| None,
                clear_copied: &|| true,
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|after_copy| {
                    waited.borrow_mut().push(after_copy);
                    true
                },
                do_action: &|action| {
                    done.borrow_mut().push(action.to_string());
                    action != "missing"
                },
            },
        );
        assert_eq!(*waited.borrow(), [CopyWait::Kind(crate::key_steps::CopyKind::Text), CopyWait::Nothing]);
        assert_eq!(*done.borrow(), ["lock-screen", "missing"]);
        // Three shortcuts were pressed, and F1 wasn't.
        client.send(&Request::QueryHeld);
        let requests = received(&mut service, 4);
        assert_eq!(requests.iter().filter(|request| **request == Request::QueryHeld).count(), 1);
    }

    #[test]
    fn a_command_waits_for_the_copy_made_for_it() {
        let (client, mut service) = client();
        let cleared = std::cell::Cell::new(0);
        let ran = std::cell::RefCell::new(Vec::new());
        client.run_steps(
            &[
                KeyStep::Press("Control+C".to_string()),
                KeyStep::Run(ShellCommand::new(r#"upload.sh "$@""#, true)),
                KeyStep::Run(ShellCommand::new(r#"echo "$GESTOS_CLIPBOARD""#, true)),
            ],
            &StepRunner {
                open_app: &|_| true,
                run: &|_, after_copy| {
                ran.borrow_mut().push(after_copy);
                Some(String::new())
            },
                show: &|_, _| {},
                fill: &|_, _, _| None,
                clear_copied: &|| {
                cleared.set(cleared.get() + 1);
                true
            },
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|_| true,
                do_action: &|_| true,
            },
        );
        assert_eq!(cleared.get(), 1);
        assert_eq!(*ran.borrow(), [CopyWait::Anything, CopyWait::Nothing]);
        // The copy shortcut was pressed.
        assert!(matches!(received(&mut service, 1)[0], Request::Key { pressed: true, .. }));
    }

    #[test]
    fn nothing_is_copied_when_what_was_copied_cant_be_cleared() {
        let (client, mut service) = client();
        let ran = std::cell::Cell::new(false);
        client.run_steps(
            &[KeyStep::Press("Control+C".to_string()), KeyStep::Run(ShellCommand::new(r#"upload.sh "$@""#, true))],
            &StepRunner {
                open_app: &|_| true,
                run: &|_, _| {
                ran.set(true);
                Some(String::new())
            },
                show: &|_, _| {},
                fill: &|_, _, _| None,
                clear_copied: &|| false,
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|_| true,
                do_action: &|_| true,
            },
        );
        assert!(!ran.get());
        client.send(&Request::QueryHeld);
        assert_eq!(received(&mut service, 1), [Request::QueryHeld]);
    }

    #[test]
    fn text_with_variables_is_filled_from_the_copy_and_the_command_before_it() {
        use crate::command_variables::TypedText;
        let (client, mut service) = client();
        let filled = std::cell::RefCell::new(Vec::new());
        client.run_steps(
            &[
                KeyStep::Type(TypedText::new("{{result}}", true)),
                KeyStep::Copy(crate::key_steps::CopyKind::Files),
                KeyStep::Run("date".into()),
                KeyStep::Copy(crate::key_steps::CopyKind::Text),
                KeyStep::Type(TypedText::new("{{clipboard}} {{result}}", true)),
                KeyStep::Type(TypedText::new("{{result}}", true)),
                KeyStep::Press("F1".to_string()),
            ],
            &StepRunner {
                open_app: &|_| true,
                run: &|_, _| Some("Today".to_string()),
                show: &|_, _| {},
                fill: &|text, after_copy, result| {
                filled.borrow_mut().push((text.text.clone(), after_copy, result.to_string()));
                // The first is typed, the second stops the steps.
                (filled.borrow().len() == 1).then(String::new)
            },
                clear_copied: &|| true,
                copy_keys: &|| Some("Control+C".to_string()),
                paste_keys: &|| Some("Control+V".to_string()),
                wait_for_copy: &|_| true,
                do_action: &|_| true,
            },
        );
        assert_eq!(
            *filled.borrow(),
            [
                ("{{result}}".to_string(), CopyWait::Nothing, String::new()),
                ("{{clipboard}} {{result}}".to_string(), CopyWait::Kind(crate::key_steps::CopyKind::Text), "Today".to_string()),
            ]
        );
        // Only the two copies' keys, not F1: four presses and releases each of Control and C.
        client.send(&Request::QueryHeld);
        let requests = received(&mut service, 9);
        assert_eq!(requests[8], Request::QueryHeld);
    }

    #[test]
    fn a_character_with_no_key_is_skipped() {
        assert_eq!(us_char_key('é'), None);
        assert_eq!(us_char_key('Q'), Some((evdev::KeyCode::KEY_Q.0, true, false)));
    }

    #[test]
    fn an_unknown_key_sends_nothing() {
        let (client, mut service) = client();
        client.keypress_string("Control_L+NoSuchKey");
        client.send(&Request::QueryHeld);
        assert_eq!(received(&mut service, 1), [Request::QueryHeld]);
    }

    #[test]
    fn held_gets_the_services_answer() {
        let (client, mut service) = client();
        let answering = client.clone();
        let answerer = std::thread::spawn(move || {
            assert_eq!(received(&mut service, 1), [Request::QueryHeld]);
            answering.answer_held(HeldKeys::from_key_codes([29]));
        });
        assert_eq!(client.held(), HeldKeys::from_key_codes([29]));
        answerer.join().unwrap();
    }

    #[test]
    fn no_answer_counts_as_nothing_held() {
        let (client, _service) = client();
        assert!(client.held().is_empty());
    }
}
