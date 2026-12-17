//! Window and workspace actions on X11 desktops that Gestos has no way of their own for, such as
//! Cinnamon and MATE. Their window managers all follow the EWMH standard, so each action is a
//! message to the window manager, as a taskbar or a pager sends it, and not a shortcut that the
//! user may have changed.

use crate::config::ActionType;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window};

type Error = Box<dyn std::error::Error>;

/// What the window manager is asked for an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Minimize,
    Close,
    Raise,
    Lower,
    Maximize,
    Restore,
    ToggleMaximized,
    ToggleFullscreen,
    /// The workspace before the current one, or after it.
    Workspace(Step),
    ToggleShowDesktop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
}

impl Request {
    /// The request for an action, if the window manager does it.
    pub fn for_action(action: &ActionType) -> Option<Request> {
        Some(match action {
            ActionType::Iconify => Request::Minimize,
            ActionType::Kill => Request::Close,
            ActionType::Raise => Request::Raise,
            ActionType::Lower => Request::Lower,
            ActionType::Maximize => Request::Maximize,
            ActionType::Restore => Request::Restore,
            ActionType::ToggleMaximized => Request::ToggleMaximized,
            ActionType::ToggleFullscreen => Request::ToggleFullscreen,
            // EWMH workspaces are a list, so left and up go back in it, as on Sway.
            ActionType::WorkspaceLeft | ActionType::WorkspaceUp => Request::Workspace(Step::Previous),
            ActionType::WorkspaceRight | ActionType::WorkspaceDown => Request::Workspace(Step::Next),
            ActionType::ShowDesktop => Request::ToggleShowDesktop,
            _ => return None,
        })
    }

    fn acts_on_window(self) -> bool {
        !matches!(self, Request::Workspace(_) | Request::ToggleShowDesktop)
    }
}

/// The workspace a step goes to, from the current one of `count`. There is none past the first or
/// the last, as Cinnamon's and MATE's own shortcuts don't go round.
pub fn workspace_after(current: u32, count: u32, step: Step) -> Option<u32> {
    match step {
        Step::Previous => current.checked_sub(1),
        Step::Next => current.checked_add(1).filter(|next| *next < count),
    }
}

/// How `_NET_WM_STATE` is changed: 0 takes states off, 1 puts them on, 2 turns them over.
const STATE_REMOVE: u32 = 0;
const STATE_ADD: u32 = 1;
const STATE_TOGGLE: u32 = 2;

/// The change that maximizes a window or restores it. A window maximized one way only counts as
/// not maximized, so that toggling it maximizes it both ways rather than turning each over.
pub fn maximize_change(request: Request, maximized_vert: bool, maximized_horz: bool) -> u32 {
    match request {
        Request::Maximize => STATE_ADD,
        Request::Restore => STATE_REMOVE,
        _ if maximized_vert && maximized_horz => STATE_REMOVE,
        _ => STATE_ADD,
    }
}

/// Says the request came from a pager or a taskbar, which window managers follow without asking
/// whether the window may be changed now.
const SOURCE_PAGER: u32 = 2;

/// ICCCM's state for a minimized window.
const ICONIC_STATE: u32 = 3;

/// `_NET_RESTACK_WINDOW`'s stack modes.
const ABOVE: u32 = 0;
const BELOW: u32 = 1;

/// Asks the window manager for the request. `Ok(false)` means there was nothing to act on: no
/// window is active, or no workspace is there.
pub fn send(request: Request) -> Result<bool, Error> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let atom = |name: &str| -> Result<u32, Error> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
    let cardinals = |window: Window, property: &str, kind: u32| -> Result<Vec<u32>, Error> {
        let reply = conn.get_property(false, window, atom(property)?, kind, 0, 64)?.reply()?;
        Ok(reply.value32().map(|values| values.collect()).unwrap_or_default())
    };
    let message = |window: Window, kind: &str, data: [u32; 5]| -> Result<(), Error> {
        let event = ClientMessageEvent::new(32, window, atom(kind)?, data);
        conn.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, event)?
            .check()?;
        Ok(())
    };

    let window = if request.acts_on_window() {
        let active = cardinals(root, "_NET_ACTIVE_WINDOW", AtomEnum::WINDOW.into())?;
        match active.first().copied().filter(|window| *window != 0) {
            Some(window) => window,
            None => return Ok(false),
        }
    } else {
        root
    };

    match request {
        Request::Minimize => message(window, "WM_CHANGE_STATE", [ICONIC_STATE, 0, 0, 0, 0])?,
        Request::Close => message(window, "_NET_CLOSE_WINDOW", [0, SOURCE_PAGER, 0, 0, 0])?,
        Request::Raise => message(window, "_NET_RESTACK_WINDOW", [SOURCE_PAGER, 0, ABOVE, 0, 0])?,
        Request::Lower => message(window, "_NET_RESTACK_WINDOW", [SOURCE_PAGER, 0, BELOW, 0, 0])?,
        Request::Maximize | Request::Restore | Request::ToggleMaximized => {
            let vert = atom("_NET_WM_STATE_MAXIMIZED_VERT")?;
            let horz = atom("_NET_WM_STATE_MAXIMIZED_HORZ")?;
            let states = cardinals(window, "_NET_WM_STATE", AtomEnum::ATOM.into())?;
            let change = maximize_change(request, states.contains(&vert), states.contains(&horz));
            message(window, "_NET_WM_STATE", [change, vert, horz, SOURCE_PAGER, 0])?;
        }
        Request::ToggleFullscreen => {
            let fullscreen = atom("_NET_WM_STATE_FULLSCREEN")?;
            message(window, "_NET_WM_STATE", [STATE_TOGGLE, fullscreen, 0, SOURCE_PAGER, 0])?;
        }
        Request::Workspace(step) => {
            let cardinal = AtomEnum::CARDINAL.into();
            let current = cardinals(root, "_NET_CURRENT_DESKTOP", cardinal)?.first().copied();
            let count = cardinals(root, "_NET_NUMBER_OF_DESKTOPS", cardinal)?.first().copied();
            let Some(target) = current.zip(count).and_then(|(current, count)| workspace_after(current, count, step))
            else {
                return Ok(false);
            };
            message(root, "_NET_CURRENT_DESKTOP", [target, 0, 0, 0, 0])?;
        }
        Request::ToggleShowDesktop => {
            let showing = cardinals(root, "_NET_SHOWING_DESKTOP", AtomEnum::CARDINAL.into())?;
            let showing = showing.first().is_some_and(|value| *value != 0);
            message(root, "_NET_SHOWING_DESKTOP", [u32::from(!showing), 0, 0, 0, 0])?;
        }
    }
    conn.flush()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_actions_are_asked_of_the_window_manager() {
        assert_eq!(Request::for_action(&ActionType::Kill), Some(Request::Close));
        assert_eq!(Request::for_action(&ActionType::Iconify), Some(Request::Minimize));
        assert_eq!(Request::for_action(&ActionType::ToggleMaximized), Some(Request::ToggleMaximized));
        assert_eq!(Request::for_action(&ActionType::WorkspaceUp), Some(Request::Workspace(Step::Previous)));
        assert_eq!(Request::for_action(&ActionType::WorkspaceRight), Some(Request::Workspace(Step::Next)));
        assert_eq!(Request::for_action(&ActionType::ShowDesktop), Some(Request::ToggleShowDesktop));
        assert_eq!(Request::for_action(&ActionType::VolumeUp), None);
    }

    #[test]
    fn workspaces_stop_at_the_first_and_the_last() {
        assert_eq!(workspace_after(1, 4, Step::Previous), Some(0));
        assert_eq!(workspace_after(0, 4, Step::Previous), None);
        assert_eq!(workspace_after(2, 4, Step::Next), Some(3));
        assert_eq!(workspace_after(3, 4, Step::Next), None);
        assert_eq!(workspace_after(0, 1, Step::Next), None);
    }

    #[test]
    fn toggling_maximizes_a_window_maximized_one_way_only() {
        assert_eq!(maximize_change(Request::ToggleMaximized, false, false), STATE_ADD);
        assert_eq!(maximize_change(Request::ToggleMaximized, true, false), STATE_ADD);
        assert_eq!(maximize_change(Request::ToggleMaximized, true, true), STATE_REMOVE);
        assert_eq!(maximize_change(Request::Maximize, true, true), STATE_ADD);
        assert_eq!(maximize_change(Request::Restore, false, false), STATE_REMOVE);
    }
}
