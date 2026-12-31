//! The input devices Gestos draws gestures with, and why each other one is left out, from what
//! sysfs says of them. Both the daemon, which listens to the mice, and the debugging information,
//! which explains the choice, look here.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Whether a bit is set in a capability bitmap as sysfs shows it: hex words of the kernel's
/// `long`, the highest first.
pub fn has_capability(bitmap: &str, bit: usize) -> bool {
    let word_bits = usize::BITS as usize;
    bitmap
        .split_whitespace()
        .rev()
        .nth(bit / word_bits)
        .and_then(|word| usize::from_str_radix(word, 16).ok())
        .is_some_and(|word| word & (1 << (bit % word_bits)) != 0)
}

/// Which devices the user turned on or off in Settings, by `InputNode::id`. The others are used or
/// left out as Gestos sees fit.
pub type Choices = BTreeMap<String, bool>;

/// What kind of pointer an input device is, from its capabilities and name in sysfs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer {
    /// A mouse, trackball or trackpoint, which moves by relative steps.
    Mouse,
    /// It reports where fingers touch it.
    Touchpad,
    /// A drawing tablet or touchscreen, which reports where it's touched.
    Tablet,
    /// The pointer of the computer a virtual machine runs on, which says where it is on the
    /// screen. It looks like a tablet, but is the virtual machine's mouse.
    VirtualMachine,
}

const BTN_TOOL_FINGER: usize = 0x145;
const KEY_A: usize = 30;

/// How the names of virtual machines' pointers start, in QEMU, SPICE, VirtualBox, VMware, Hyper-V
/// and Xen. Only looked at for devices that say where they are, like a tablet: the mice these also
/// have are used as any other.
const VIRTUAL_MACHINE_POINTERS: [&str; 7] = [
    "QEMU ",
    SPICE_POINTER,
    "VirtualBox ",
    "VirtualPS/2 VMware ",
    "VMware ",
    "Microsoft Vmbus ",
    "Xen Virtual Pointer",
];
/// The pointer SPICE's agent makes in the virtual machine, through uinput as Gestos makes its own.
const SPICE_POINTER: &str = "spice vdagent tablet";

fn is_virtual_machine_pointer(name: &str) -> bool {
    VIRTUAL_MACHINE_POINTERS.iter().any(|start| name.starts_with(start))
}

/// Whether a device covers the screen with as many units across as down, whatever its shape, so
/// that what's drawn with it is squeezed. SPICE's counts pixels.
pub fn squeezes_the_screen(name: &str) -> bool {
    is_virtual_machine_pointer(name) && name != SPICE_POINTER
}

/// Whether Gestos draws gestures with an input device, and if not, why not.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// It's used to draw gestures.
    Used,
    /// It's one of Gestos's own virtual mice, which forward a mouse it listens to.
    Gestos,
    /// It has neither the button that draws nor a pointer to move.
    NotAPointer,
    /// It moves a pointer, but has no button with this code.
    NoButton(u16),
    /// It's a touchpad or tablet, which is only used when there's no mouse.
    TouchpadBesideMouse,
    /// The user turned it off in Settings.
    TurnedOff,
    /// Its device node isn't ready to be opened yet.
    NotReady,
    /// X11 has turned it off or detached it from the pointer.
    OffInX11,
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Verdict::Used => write!(f, "used to draw gestures"),
            Verdict::Gestos => write!(f, "left out, as it's Gestos's own virtual mouse"),
            Verdict::NotAPointer => write!(f, "left out, as it isn't a mouse"),
            Verdict::NoButton(code) => {
                write!(f, "left out, as it has no button {}", crate::uinput::button_number(*code))
            }
            Verdict::TouchpadBesideMouse => write!(f, "left out, as touchpads are only used when there's no mouse"),
            Verdict::TurnedOff => write!(f, "left out, as it's turned off in Settings"),
            Verdict::NotReady => write!(f, "left out until it's ready to be opened"),
            Verdict::OffInX11 => write!(f, "left out, as X11 turned it off or detached it"),
        }
    }
}

/// An input device's node, its name, and whether Gestos uses it.
#[derive(Debug, Clone, PartialEq)]
pub struct InputNode {
    /// The `N` of `/dev/input/eventN`.
    pub number: u32,
    pub name: String,
    /// What tells it from other devices wherever it's plugged in, for the user's choices: its
    /// vendor, product and name. Two of the same model have the same one.
    pub id: String,
    /// What it is, if it can draw gestures.
    pub pointer: Option<Pointer>,
    pub verdict: Verdict,
}

impl InputNode {
    pub fn path(&self) -> String {
        format!("/dev/input/event{}", self.number)
    }
}

impl fmt::Display for InputNode {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} \"{}\": {}", self.path(), self.name, self.verdict)
    }
}

/// What a device in sysfs is, before the others are known: whether it's one of Gestos's own,
/// which kind of pointer, and whether it has the button that draws.
fn kind(device: &Path, name: &str, trigger_code: u16) -> Result<Pointer, Verdict> {
    let resolved = fs::canonicalize(device).map_err(|_| Verdict::NotAPointer)?;
    let capability = |name: &str| {
        fs::read_to_string(device.join("device/capabilities").join(name)).unwrap_or_default()
    };
    let keys = capability("key");
    // Gestos's own virtual devices forward a grabbed mouse, and one would grab what it forwards.
    // They have the name of the one they forward, but also a keyboard's keys, which SPICE's
    // doesn't. Bluetooth LE mice are virtual too, but under uhid, and count.
    let is_spice = name == SPICE_POINTER && !has_capability(&keys, KEY_A);
    if resolved.to_string_lossy().contains("/devices/virtual/input/") && !is_spice {
        return Err(Verdict::Gestos);
    }
    // X and Y are the first two axes, of either kind.
    let has_axes = |bitmap: String| has_capability(&bitmap, 0) && has_capability(&bitmap, 1);
    let pointer = if has_axes(capability("rel")) {
        Pointer::Mouse
    } else if !has_axes(capability("abs")) {
        return Err(Verdict::NotAPointer);
    } else if has_capability(&keys, BTN_TOOL_FINGER) {
        Pointer::Touchpad
    } else if is_virtual_machine_pointer(name) {
        Pointer::VirtualMachine
    } else {
        Pointer::Tablet
    };
    if has_capability(&keys, trigger_code as usize) {
        Ok(pointer)
    } else {
        Err(Verdict::NoButton(trigger_code))
    }
}

/// A device's `InputNode::id`, from sysfs.
fn device_id(device: &Path, name: &str) -> String {
    let number = |file: &str| {
        fs::read_to_string(device.join("device/id").join(file))
            .map(|number| number.trim().to_string())
            .unwrap_or_else(|_| "0000".to_string())
    };
    format!("{}:{} {name}", number("vendor"), number("product"))
}

/// Every input device in a sysfs tree like /sys/class/input, by number, and whether it's used:
/// every mouse with the trigger button, as a laptop's touchpad or a second mouse can come first.
/// Touchpads are only used when there's no mouse, as forwarding one leaves out what makes it a
/// touchpad, like multitouch. What the user chose for a device comes before both. Of those, one
/// whose node isn't ready yet, or that X11 left out, isn't used for now.
pub fn survey(
    sys_input: &Path,
    trigger_code: u16,
    is_ready: impl Fn(&Path) -> bool,
    left_out: &[PathBuf],
    choices: &Choices,
) -> Vec<InputNode> {
    let mut found: Vec<(u32, String, String, Result<Pointer, Verdict>)> = fs::read_dir(sys_input)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let number = name.strip_prefix("event")?.parse().ok()?;
            let device_name = fs::read_to_string(entry.path().join("device/name"))
                .map(|name| name.trim().to_string())
                .unwrap_or_default();
            let id = device_id(&entry.path(), &device_name);
            let kind = kind(&entry.path(), &device_name, trigger_code);
            Some((number, device_name, id, kind))
        })
        .collect();
    found.sort_by_key(|(number, ..)| *number);
    let any_mouse = found.iter().any(|(.., kind)| matches!(kind, Ok(Pointer::Mouse | Pointer::VirtualMachine)));
    found
        .into_iter()
        .map(|(number, name, id, kind)| {
            let node = PathBuf::from(format!("/dev/input/event{number}"));
            let pointer = kind.as_ref().ok().copied();
            let chosen = choices.get(&id).copied();
            let verdict = match kind {
                Err(verdict) => verdict,
                Ok(_) if chosen == Some(false) => Verdict::TurnedOff,
                Ok(Pointer::Touchpad | Pointer::Tablet) if any_mouse && chosen.is_none() => {
                    Verdict::TouchpadBesideMouse
                }
                Ok(_) if !is_ready(&node) => Verdict::NotReady,
                Ok(_) if is_left_out(&node, left_out) => Verdict::OffInX11,
                Ok(_) => Verdict::Used,
            };
            InputNode { number, name, id, pointer, verdict }
        })
        .collect()
}

/// The devices in a sysfs tree to draw gestures with, whatever their nodes or X11 say.
pub fn find_pointer_devices(sys_input: &Path, trigger_code: u16) -> Vec<String> {
    survey(sys_input, trigger_code, |_| true, &[], &Choices::new())
        .into_iter()
        .filter(|node| node.verdict == Verdict::Used)
        .map(|node| node.path())
        .collect()
}

/// Whether udev has set up a device node for the users who may open it. The kernel makes it
/// root's alone, and udev then gives it to a group, or to the user at the seat.
pub fn is_set_up(node: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(node).is_ok_and(|meta| meta.gid() != 0 || meta.mode() & 0o077 != 0)
}

/// Whether a device node is one of these, however either is named.
fn is_left_out(node: &Path, left_out: &[PathBuf]) -> bool {
    let resolved = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let node = resolved(node);
    left_out.iter().any(|other| resolved(other) == node)
}

/// Every input device this computer has now, and whether it's used to draw gestures.
pub fn survey_now(trigger_code: u16, choices: &Choices) -> Vec<InputNode> {
    #[cfg(target_os = "linux")]
    let left_out = crate::x11_inputs::left_out_by_x11();
    #[cfg(not(target_os = "linux"))]
    let left_out = Vec::new();
    survey(Path::new("/sys/class/input"), trigger_code, is_set_up, &left_out, choices)
}

/// What changed between two surveys, as lines for the log: devices that came, went, or are now
/// used or left out for another reason.
pub fn changes(before: &[InputNode], after: &[InputNode]) -> Vec<String> {
    let mut lines = Vec::new();
    for node in after {
        match before.iter().find(|old| old.number == node.number) {
            None => lines.push(format!("Device added: {node}")),
            Some(old) if old.name != node.name => {
                lines.push(format!("Device removed: {old}"));
                lines.push(format!("Device added: {node}"));
            }
            Some(old) if old.verdict != node.verdict => lines.push(format!("Device changed: {node}")),
            Some(_) => {}
        }
    }
    for old in before {
        if !after.iter().any(|node| node.number == old.number) {
            lines.push(format!("Device removed: {} \"{}\"", old.path(), old.name));
        }
    }
    lines
}

/// Which mice a `gestosd` listens to, by which of its threads, as it writes them for the
/// debugging information to show.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listening {
    pub pid: u32,
    pub button: i32,
    /// Each thread's name, and the device node it listens to.
    pub listeners: Vec<(String, String)>,
}

impl Listening {
    /// Where a `gestosd` writes it, in the user's runtime folder.
    pub fn path() -> Option<PathBuf> {
        std::env::var_os("XDG_RUNTIME_DIR").map(|dir| Path::new(&dir).join("gestosd-mice"))
    }

    pub fn encode(&self) -> String {
        let mut text = format!("pid {}\nbutton {}\n", self.pid, self.button);
        for (thread, device) in &self.listeners {
            text.push_str(&format!("{thread}\t{device}\n"));
        }
        text
    }

    pub fn decode(text: &str) -> Option<Listening> {
        let mut lines = text.lines();
        let pid = lines.next()?.strip_prefix("pid ")?.parse().ok()?;
        let button = lines.next()?.strip_prefix("button ")?.parse().ok()?;
        let listeners = lines
            .filter_map(|line| line.split_once('\t'))
            .map(|(thread, device)| (thread.to_string(), device.to_string()))
            .collect();
        Some(Listening { pid, button, listeners })
    }

    /// The thread listening to a device, however either is named.
    pub fn thread_for(&self, node: &str) -> Option<&str> {
        let node = Path::new(node);
        self.listeners
            .iter()
            .find(|(_, device)| is_left_out(node, &[PathBuf::from(device)]))
            .map(|(thread, _)| thread.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_bits_count_from_the_last_word() {
        // BTN_RIGHT is 0x111: bit 17 of the fifth 64-bit word, in a mouse's key bitmap.
        let mouse_keys = "70000 0 0 0 0";
        assert!(has_capability(mouse_keys, 0x111));
        assert!(has_capability(mouse_keys, 0x110));
        assert!(!has_capability(mouse_keys, 0x113));
        assert!(has_capability("143", 0));
        assert!(has_capability("143", 1));
        assert!(!has_capability("140", 0));
        assert!(!has_capability("", 0));
    }

    /// A sysfs tree of input devices, like /sys/class/input, that goes away after the test.
    struct FakeSysfs(PathBuf);

    impl FakeSysfs {
        fn new(test: &str) -> Self {
            let root = std::env::temp_dir()
                .join(format!("gestosd-sysfs-{}-{}", test, std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("class")).unwrap();
            FakeSysfs(root)
        }

        fn class(&self) -> PathBuf {
            self.0.join("class")
        }

        fn add_named(&self, event: u32, under: &str, name: &str, key: &str, rel: &str, abs: &str) {
            self.add(event, under, key, rel, abs);
            let device = self.0.join(under).join(format!("input{event}/event{event}/device"));
            fs::write(device.join("name"), format!("{name}\n")).unwrap();
        }

        fn add(&self, event: u32, under: &str, key: &str, rel: &str, abs: &str) {
            let node = self.0.join(under).join(format!("input{event}/event{event}"));
            let capabilities = node.join("device/capabilities");
            fs::create_dir_all(&capabilities).unwrap();
            for (name, bitmap) in [("key", key), ("rel", rel), ("abs", abs)] {
                fs::write(capabilities.join(name), format!("{bitmap}\n")).unwrap();
            }
            std::os::unix::fs::symlink(&node, self.class().join(format!("event{event}")))
                .unwrap();
        }
    }

    impl Drop for FakeSysfs {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const MOUSE_KEYS: &str = "1f0000 0 0 0 0";
    const MOUSE_AXES: &str = "143";
    const XY: &str = "3";
    const KEYBOARD_KEYS: &str = "fffffffffffffffe";

    #[test]
    fn every_mouse_with_the_trigger_button_is_used() {
        let sysfs = FakeSysfs::new("mice");
        sysfs.add(3, "devices/pci/usb1", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add(12, "devices/pci/usb2", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add(4, "devices/platform/i8042", KEYBOARD_KEYS, "0", "0");
        assert_eq!(
            find_pointer_devices(&sysfs.class(), 0x111),
            ["/dev/input/event3", "/dev/input/event12"]
        );
    }

    #[test]
    fn a_touchpad_is_only_used_without_a_mouse() {
        let sysfs = FakeSysfs::new("touchpad");
        // Its buttons, and the touch and finger counts a touchpad has.
        sysfs.add(5, "devices/platform/i8042", "420 30000 0 0 0 0", "0", XY);
        assert_eq!(find_pointer_devices(&sysfs.class(), 0x111), ["/dev/input/event5"]);
        sysfs.add(9, "devices/pci/usb1", MOUSE_KEYS, MOUSE_AXES, "0");
        assert_eq!(find_pointer_devices(&sysfs.class(), 0x111), ["/dev/input/event9"]);
    }

    /// A UTM virtual machine, as its Linux sees it: QEMU's mouse and tablet, and SPICE's agent's.
    fn add_virtual_machine(sysfs: &FakeSysfs) {
        sysfs.add_named(1, "devices/pci/usb1", "QEMU QEMU USB Tablet", "70000 0 0 0 0", "900", XY);
        sysfs.add_named(2, "devices/pci/usb2", "QEMU QEMU USB Mouse", MOUSE_KEYS, "903", "0");
        sysfs.add_named(4, "devices/virtual/input", SPICE_POINTER, MOUSE_KEYS, "100", XY);
    }

    #[test]
    fn a_virtual_machines_pointers_are_used_beside_its_mouse() {
        let sysfs = FakeSysfs::new("virtual-machine");
        add_virtual_machine(&sysfs);
        // What Gestos forwards SPICE's pointer with, which has its name and a keyboard's keys.
        let forwarder = "1f0000 7fffffffffffffff ffffffffffffffff ffffffffffffffff fffffffffffffffe";
        sysfs.add_named(5, "devices/virtual/input", SPICE_POINTER, forwarder, "100", XY);
        assert_eq!(
            find_pointer_devices(&sysfs.class(), 0x111),
            ["/dev/input/event1", "/dev/input/event2", "/dev/input/event4"]
        );
    }

    #[test]
    fn a_drawing_tablet_is_left_out_beside_a_mouse() {
        let sysfs = FakeSysfs::new("tablet");
        sysfs.add(3, "devices/pci/usb1", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add_named(6, "devices/pci/usb2", "Wacom Intuos S Pen", "1c03 70000 0 0 0 0", "0", XY);
        assert_eq!(find_pointer_devices(&sysfs.class(), 0x111), ["/dev/input/event3"]);
    }

    #[test]
    fn the_users_choice_for_a_device_comes_first() {
        let sysfs = FakeSysfs::new("choices");
        sysfs.add_named(3, "devices/pci/usb1", "Mouse", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add_named(5, "devices/platform/i8042", "Touchpad", "420 30000 0 0 0 0", "0", XY);
        let used = |choices: &[(&str, bool)]| -> Vec<u32> {
            let choices = choices.iter().map(|(id, on)| (id.to_string(), *on)).collect();
            survey(&sysfs.class(), 0x111, |_| true, &[], &choices)
                .into_iter()
                .filter(|node| node.verdict == Verdict::Used)
                .map(|node| node.number)
                .collect()
        };
        assert_eq!(used(&[]), [3]);
        assert_eq!(used(&[("0000:0000 Touchpad", true)]), [3, 5]);
        // A mouse that's off is still there, so the touchpad doesn't start drawing by itself.
        assert_eq!(used(&[("0000:0000 Mouse", false)]), [] as [u32; 0]);
    }

    #[test]
    fn only_pointers_with_square_units_squeeze_the_screen() {
        assert!(squeezes_the_screen("QEMU QEMU USB Tablet"));
        assert!(!squeezes_the_screen(SPICE_POINTER));
        assert!(!squeezes_the_screen("Wacom Intuos S Pen"));
    }

    #[test]
    fn a_mouse_without_the_trigger_button_is_left_out() {
        let sysfs = FakeSysfs::new("buttons");
        sysfs.add(3, "devices/pci/usb1", MOUSE_KEYS, MOUSE_AXES, "0");
        assert!(find_pointer_devices(&sysfs.class(), 0x116).is_empty());
    }

    #[test]
    fn gestos_own_forwarders_are_left_out() {
        let sysfs = FakeSysfs::new("virtual");
        sysfs.add(3, "devices/pci/usb1", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add(20, "devices/virtual/input", MOUSE_KEYS, MOUSE_AXES, "0");
        // Bluetooth LE mice are virtual too, but under uhid, and count.
        sysfs.add(21, "devices/virtual/misc/uhid/0005:046D:B023.0001", MOUSE_KEYS, MOUSE_AXES, "0");
        assert_eq!(
            find_pointer_devices(&sysfs.class(), 0x111),
            ["/dev/input/event3", "/dev/input/event21"]
        );
    }

    #[test]
    fn each_device_says_why_it_is_used_or_left_out() {
        let sysfs = FakeSysfs::new("verdicts");
        sysfs.add(3, "devices/pci/usb1", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add(4, "devices/platform/i8042", KEYBOARD_KEYS, "0", "0");
        sysfs.add(5, "devices/platform/i8042", "420 30000 0 0 0 0", "0", XY);
        sysfs.add(6, "devices/pci/usb2", "10000 0 0 0 0", MOUSE_AXES, "0");
        sysfs.add(7, "devices/pci/usb3", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add(8, "devices/pci/usb4", MOUSE_KEYS, MOUSE_AXES, "0");
        sysfs.add(20, "devices/virtual/input", MOUSE_KEYS, MOUSE_AXES, "0");
        let ready = |node: &Path| !node.ends_with("event7");
        let verdicts: Vec<_> = survey(&sysfs.class(), 0x111, ready, &[PathBuf::from("/dev/input/event8")], &Choices::new())
            .into_iter()
            .map(|node| (node.number, node.verdict))
            .collect();
        assert_eq!(
            verdicts,
            [
                (3, Verdict::Used),
                (4, Verdict::NotAPointer),
                (5, Verdict::TouchpadBesideMouse),
                (6, Verdict::NoButton(0x111)),
                (7, Verdict::NotReady),
                (8, Verdict::OffInX11),
                (20, Verdict::Gestos),
            ]
        );
    }

    #[test]
    fn a_device_is_logged_when_it_comes_goes_or_is_used_otherwise() {
        let node = |number, name: &str, verdict| InputNode {
            number,
            name: name.to_string(),
            id: String::new(),
            pointer: None,
            verdict,
        };
        let before = [node(3, "Mouse", Verdict::Used), node(4, "Keyboard", Verdict::NotAPointer)];
        let after = [node(3, "Mouse", Verdict::OffInX11), node(9, "Trackball", Verdict::Used)];
        assert_eq!(
            changes(&before, &after),
            [
                "Device changed: /dev/input/event3 \"Mouse\": left out, as X11 turned it off or detached it",
                "Device added: /dev/input/event9 \"Trackball\": used to draw gestures",
                "Device removed: /dev/input/event4 \"Keyboard\"",
            ]
        );
        assert!(changes(&after, &after).is_empty());
    }

    #[test]
    fn which_thread_listens_to_which_mouse_is_read_back() {
        let listening = Listening {
            pid: 812,
            button: 3,
            listeners: vec![("listener 1".to_string(), "/dev/input/event4".to_string())],
        };
        let read = Listening::decode(&listening.encode()).unwrap();
        assert_eq!(read, listening);
        assert_eq!(read.thread_for("/dev/input/event4"), Some("listener 1"));
        assert_eq!(read.thread_for("/dev/input/event8"), None);
        assert!(Listening::decode("something else").is_none());
    }
}
