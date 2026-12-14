//! The mice that X11 was told to leave alone. Gestos reads mice below X11 and forwards them
//! through a virtual mouse of its own, which X11 takes as a new one, so a mouse that was disabled
//! with `xinput disable`, or floated off the pointer with `xinput float`, would move the pointer
//! again if Gestos listened to it.

use std::path::PathBuf;

/// What X11 says about one of its input devices.
#[derive(Debug, Clone, PartialEq)]
pub struct X11Input {
    /// Whether it's on, as `xinput enable` and `xinput disable` set it.
    pub enabled: bool,
    /// Whether it's floating, so that it moves no pointer.
    pub floating: bool,
    /// Whether it's a pointer, attached or floating, rather than a keyboard or a master device.
    pub pointer: bool,
    /// The device node it reads, where its driver says.
    pub node: Option<PathBuf>,
}

/// The device nodes of the pointers that X11 has disabled or floated.
pub fn left_out(inputs: &[X11Input]) -> Vec<PathBuf> {
    inputs
        .iter()
        .filter(|input| input.pointer && (!input.enabled || input.floating))
        .filter_map(|input| input.node.clone())
        .collect()
}

/// The device nodes of the pointers that X11 has disabled or floated, or none outside an X11
/// session or when X11 can't say.
pub fn left_out_by_x11() -> Vec<PathBuf> {
    if !crate::active_app::is_x11_session() {
        return Vec::new();
    }
    match x11::inputs() {
        Ok(inputs) => left_out(&inputs),
        Err(e) => {
            eprintln!("gestosd: Couldn't ask X11 which mice are disabled: {e}");
            Vec::new()
        }
    }
}

/// Calls `changed` each time X11 enables, disables, floats or attaches a device, in a thread of
/// its own. Does nothing outside an X11 session.
pub fn watch_x11_inputs(changed: impl Fn() + Send + 'static) {
    if !crate::active_app::is_x11_session() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = x11::watch(&changed) {
            eprintln!("gestosd: Stopped watching which mice X11 disables: {e}");
        }
    });
}

mod x11 {
    use super::X11Input;
    use std::path::PathBuf;
    use x11rb::connection::Connection;
    use x11rb::protocol::xinput::{self, ConnectionExt as _, DeviceType};
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    type Error = Box<dyn std::error::Error>;

    /// Every input device X11 has, with the node each reads.
    pub fn inputs() -> Result<Vec<X11Input>, Error> {
        let (conn, _) = x11rb::connect(None)?;
        conn.xinput_xi_query_version(2, 0)?.reply()?;
        let node_atom = conn.intern_atom(true, b"Device Node")?.reply()?.atom;
        let devices = conn.xinput_xi_query_device(xinput::Device::ALL)?.reply()?.infos;
        devices
            .into_iter()
            .map(|device| {
                let node = if node_atom == 0 {
                    None
                } else {
                    let reply = conn
                        .xinput_xi_get_property(device.deviceid, false, node_atom, u32::from(AtomEnum::ANY), 0, 1024)?
                        .reply()?;
                    match reply.items {
                        xinput::XIGetPropertyItems::Data8(bytes) if !bytes.is_empty() => {
                            let text = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
                            Some(PathBuf::from(String::from_utf8_lossy(text).into_owned()))
                        }
                        _ => None,
                    }
                };
                Ok(X11Input {
                    enabled: device.enabled,
                    floating: device.type_ == DeviceType::FLOATING_SLAVE,
                    pointer: device.type_ == DeviceType::SLAVE_POINTER || device.type_ == DeviceType::FLOATING_SLAVE,
                    node,
                })
            })
            .collect()
    }

    /// Calls `changed` each time the devices X11 has, or how they're set up, change.
    pub fn watch(changed: &dyn Fn()) -> Result<(), Error> {
        use x11rb::protocol::Event;
        let (conn, screen) = x11rb::connect(None)?;
        conn.xinput_xi_query_version(2, 0)?.reply()?;
        let root = conn.setup().roots[screen].root;
        let mask = xinput::EventMask { deviceid: xinput::Device::ALL.into(), mask: vec![xinput::XIEventMask::HIERARCHY] };
        conn.xinput_xi_select_events(root, &[mask])?.check()?;
        loop {
            if let Event::XinputHierarchy(_) = conn.wait_for_event()? {
                changed();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(pointer: bool, enabled: bool, floating: bool, node: &str) -> X11Input {
        X11Input { enabled, floating, pointer, node: Some(PathBuf::from(node)) }
    }

    #[test]
    fn disabled_and_floating_pointers_are_left_out() {
        let inputs = [
            input(true, true, false, "/dev/input/event4"),
            input(true, false, false, "/dev/input/event8"),
            input(true, true, true, "/dev/input/event19"),
            X11Input { enabled: false, floating: false, pointer: true, node: None },
        ];
        assert_eq!(left_out(&inputs), [PathBuf::from("/dev/input/event8"), PathBuf::from("/dev/input/event19")]);
    }

    #[test]
    fn a_disabled_keyboard_leaves_no_mouse_out() {
        assert!(left_out(&[input(false, false, false, "/dev/input/event3")]).is_empty());
    }
}
