//! The session and system buses, each connected once and shared. Connecting takes a socket, a
//! handshake and a thread, and tells every program on the bus of a new name and of its going
//! away, which a gesture would otherwise wait for each time it asks the desktop something.

use std::sync::Mutex;
use zbus::blocking::Connection;

static SESSION: Mutex<Option<Connection>> = Mutex::new(None);
static SYSTEM: Mutex<Option<Connection>> = Mutex::new(None);

/// The connection kept, or a new one, which is kept if it could be made.
fn shared(kept: &Mutex<Option<Connection>>, connect: fn() -> zbus::Result<Connection>) -> zbus::Result<Connection> {
    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(conn) = kept.as_ref() {
        return Ok(conn.clone());
    }
    let conn = connect()?;
    *kept = Some(conn.clone());
    Ok(conn)
}

/// This user's session bus. Only for calls: what serves objects or listens to signals has a
/// connection of its own, so that what it receives isn't mixed with others'.
pub fn session() -> zbus::Result<Connection> {
    shared(&SESSION, Connection::session)
}

/// The system bus, as `session` is shared.
pub fn system() -> zbus::Result<Connection> {
    shared(&SYSTEM, Connection::system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_bus_is_connected_once() {
        let Ok(first) = session() else { return };
        let second = session().unwrap();
        assert_eq!(first.unique_name(), second.unique_name());
    }
}
