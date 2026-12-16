//! The session and system buses, each connected once and shared. Connecting takes a socket, a
//! handshake and a thread, and tells every program on the bus of a new name and of its going
//! away, which a gesture would otherwise wait for each time it asks the desktop something.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;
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

/// How many questions `within` gave up waiting for that still have no answer.
static UNANSWERED: AtomicUsize = AtomicUsize::new(0);

/// At most this many unanswered questions wait in the background. A desktop that stopped answering
/// isn't asked again until one of them is answered, so their threads don't pile up.
const MAX_UNANSWERED: usize = 4;

/// The answer to `ask`, or `None` if it doesn't come within `timeout`. A D-Bus call waits forever
/// for a program that's stuck, such as a desktop whose extension hangs, and the one asking must
/// not: a mouse's listener would stop running gestures. So the question is asked on a thread of
/// its own, which ends when the answer comes, however late.
pub fn within<T: Send + 'static>(timeout: Duration, ask: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if UNANSWERED.load(Ordering::Relaxed) >= MAX_UNANSWERED {
        return None;
    }
    let (answer, answered) = std::sync::mpsc::sync_channel(1);
    // Whether the one asking gave up, decided under the lock so an answer is either taken or
    // counted as come, never neither.
    let given_up = std::sync::Arc::new(Mutex::new(false));
    let gave_up = std::sync::Arc::clone(&given_up);
    let asked = std::thread::Builder::new().name("question".into()).spawn(move || {
        let value = ask();
        let gave_up = gave_up.lock().unwrap_or_else(|e| e.into_inner());
        if *gave_up {
            UNANSWERED.fetch_sub(1, Ordering::Relaxed);
        } else {
            let _ = answer.send(value);
        }
    });
    if asked.is_err() {
        return None;
    }
    match answered.recv_timeout(timeout) {
        Ok(value) => return Some(value),
        // It failed, and won't answer.
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
    }
    let mut given_up = given_up.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(value) = answered.try_recv() {
        return Some(value);
    }
    *given_up = true;
    UNANSWERED.fetch_add(1, Ordering::Relaxed);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_in_time_is_given() {
        assert_eq!(within(Duration::from_secs(5), || 42), Some(42));
    }

    #[test]
    fn a_question_not_answered_in_time_is_given_up() {
        let started = std::time::Instant::now();
        let answer = within(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_millis(500));
            1
        });
        assert_eq!(answer, None);
        assert!(started.elapsed() < Duration::from_millis(400));
    }

    #[test]
    fn the_session_bus_is_connected_once() {
        let Ok(first) = session() else { return };
        let second = session().unwrap();
        assert_eq!(first.unique_name(), second.unique_name());
    }
}
