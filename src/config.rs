use crate::command_variables::ShellCommand;
use crate::key_steps::{describe_steps, format_steps, parse_steps, KeyStep};
use crate::modifiers::Modifiers;
use crate::protractor::Point2D;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// The beginnings of GNOME's shortcut names that act on the window in use, from
/// `org.gnome.desktop.wm.keybindings` and Mutter's own.
const GNOME_WINDOW_KEYS: &[&str] = &[
    "move-to-", "toggle-tiled", "toggle-maximized", "toggle-fullscreen", "toggle-above",
    "toggle-on-all-workspaces", "toggle-shaded", "maximize", "unmaximize", "minimize", "close",
    "begin-move", "begin-resize", "raise", "lower", "activate-window-menu", "screenshot-window",
];

/// The Mac's own actions that act on the window in front.
const MAC_WINDOW_KEYS: &[&str] = &[
    "center-window", "left-half", "right-half", "top-half", "bottom-half", "arrange-left-right",
    "arrange-right-left", "arrange-top-bottom", "arrange-bottom-top", "arrange-left-quarters",
    "arrange-right-quarters", "arrange-top-quarters", "arrange-bottom-quarters", "previous-size",
    "next-display",
];
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionType {
    Iconify,
    Kill,
    Lower,
    Raise,
    Maximize,
    Restore,
    ToggleMaximized,
    Keypress(String),
    /// Shortcuts, text and pauses, in order. With no steps, it's the generic action to fill in.
    Keyboard(Vec<KeyStep>),
    /// An action template's steps, by the template's ID, read each time it runs so that an updated
    /// template is followed.
    Template(String),
    Execute(crate::command_variables::ShellCommand),
    WorkspaceLeft,
    WorkspaceRight,
    WorkspaceUp,
    WorkspaceDown,
    ShowOverview,
    ShowAppGrid,
    Click(Option<i32>),
    ToggleFullscreen,
    ToggleTileWindows,
    ShowDesktop,
    LockScreen,
    Terminal,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    MediaPlay,
    MediaNext,
    MediaPrev,
    Www,
    Home,
    Email,
    Search,
    Calculator,
    ControlCenter,
    Logout,
    Screenshot,
    ScreenshotWindow,
    ScreenshotArea,
    Gnome(String),
    /// One of macOS's own actions, by its key, as `Gnome` is one of GNOME's shortcuts: only
    /// Gestos for macOS runs them.
    Mac(String),
    Kde(String, String),
    Abort,
    /// Opens the text selected, as a web address, email address or file, works it out as a sum,
    /// or searches the web for it.
    Lookup,
    /// Turns controlling windows with the middle button on or off.
    ToggleMiddleButtonWindows,
    /// Turns GNOME's pasting of the selected text with a middle click on or off.
    ToggleMiddleClickPaste,
    /// Opens a folder in the file manager: a path, or the address of one on another computer.
    OpenFolder(String),
    /// Experimental: the wheel adjusts a level, like the volume, instead of scrolling, until it
    /// rests for a moment or a button is clicked.
    WheelSlider(crate::slider::SliderTarget),
    /// Opens an action wheel, by its ID, around the pointer.
    OpenActionWheel(String),
}

impl ActionType {
    /// Whether the action applies to the active app or its window, like Close Window, a keyboard
    /// shortcut or typing, so that with "Target App" set to "App Under Pointer" the window under
    /// the pointer is made active first. Opening an app or changing the volume doesn't, and
    /// leaves the active window as it is.
    pub fn acts_on_active_app(&self) -> bool {
        use ActionType::*;
        match self {
            Iconify | Kill | Lower | Raise | Maximize | Restore | ToggleMaximized | ToggleFullscreen
            | ScreenshotWindow | Keypress(_) | Template(_) | Lookup => true,
            // A command's variables can be the selected text or the active window's.
            Execute(command) => command.variables,
            // Steps before the first app opened go to the active one; those after it, to that app.
            Keyboard(steps) => steps
                .iter()
                .take_while(|step| !matches!(step, crate::key_steps::KeyStep::Open(_)))
                .any(|step| match step {
                    crate::key_steps::KeyStep::Press(_)
                    | crate::key_steps::KeyStep::Type(_)
                    | crate::key_steps::KeyStep::Copy(_)
                    | crate::key_steps::KeyStep::Paste => true,
                    crate::key_steps::KeyStep::Run(command) => command.variables,
                    crate::key_steps::KeyStep::Action(action) => {
                        ActionType::from_string(action).is_some_and(|action| action.acts_on_active_app())
                    }
                    _ => false,
                }),
            // GNOME's shortcuts for the window in use, like "move-to-workspace-left".
            Gnome(key) => GNOME_WINDOW_KEYS.iter().any(|prefix| key.starts_with(prefix)),
            Mac(key) => MAC_WINDOW_KEYS.contains(&key.as_str()),
            _ => false,
        }
    }

    pub fn from_string(s: &str) -> Option<Self> {
        let s = s.trim();
        let mut parts = s.splitn(2, [' ', '\t']);
        let cmd = parts.next()?.to_lowercase();
        let arg = parts.next().unwrap_or("").trim().to_string();

        match cmd.as_str() {
            "iconify" => Some(ActionType::Iconify),
            "kill" => Some(ActionType::Kill),
            "lower" => Some(ActionType::Lower),
            "raise" => Some(ActionType::Raise),
            "maximize" => Some(ActionType::Maximize),
            "restore" => Some(ActionType::Restore),
            "toggle-maximized" => Some(ActionType::ToggleMaximized),
            "keypress" | "keys" => {
                let normalized = arg.replace("_L", "").replace("_R", "");
                Some(ActionType::Keypress(normalized))
            }
            "keyboard" => Some(ActionType::Keyboard(parse_steps(&arg))),
            "template" if !arg.is_empty() => Some(ActionType::Template(arg)),
            "exec" => Some(ActionType::Execute(ShellCommand::new(arg, false))),
            "exec-with-variables" => Some(ActionType::Execute(ShellCommand::new(arg, true))),
            "workspace-left" => Some(ActionType::WorkspaceLeft),
            "workspace-right" => Some(ActionType::WorkspaceRight),
            "workspace-up" => Some(ActionType::WorkspaceUp),
            "workspace-down" => Some(ActionType::WorkspaceDown),
            "show-overview" => Some(ActionType::ShowOverview),
            "show-app-grid" => Some(ActionType::ShowAppGrid),
            "click" => {
                let btn = arg.parse::<i32>().ok();
                Some(ActionType::Click(btn))
            }
            "toggle-fullscreen" => Some(ActionType::ToggleFullscreen),
            "toggle-tile-windows" => Some(ActionType::ToggleTileWindows),
            // Arranging was its own action while it was being tried, before it became tiling.
            "toggle-arrange-windows" => Some(ActionType::ToggleTileWindows),
            "show-desktop" => Some(ActionType::ShowDesktop),
            "lock-screen" => Some(ActionType::LockScreen),
            "terminal" => Some(ActionType::Terminal),
            "volume-up" => Some(ActionType::VolumeUp),
            "volume-down" => Some(ActionType::VolumeDown),
            "volume-mute" => Some(ActionType::VolumeMute),
            "media-play" => Some(ActionType::MediaPlay),
            "media-next" => Some(ActionType::MediaNext),
            "media-prev" => Some(ActionType::MediaPrev),
            "www" => Some(ActionType::Www),
            "home" => Some(ActionType::Home),
            // With no folder, it's "Other Folder", before a folder is chosen for it.
            "open-folder" => Some(ActionType::OpenFolder(arg)),
            "email" => Some(ActionType::Email),
            "search" => Some(ActionType::Search),
            "calculator" => Some(ActionType::Calculator),
            "control-center" => Some(ActionType::ControlCenter),
            "logout" => Some(ActionType::Logout),
            "screenshot" => Some(ActionType::Screenshot),
            "screenshot-window" => Some(ActionType::ScreenshotWindow),
            "screenshot-area" => Some(ActionType::ScreenshotArea),
            "gnome" => Some(ActionType::Gnome(arg)),
            "mac" if !arg.is_empty() => Some(ActionType::Mac(arg)),
            "kde" => {
                let mut parts = arg.splitn(2, [' ', '\t']);
                let comp = parts.next()?.to_string();
                let short = parts.next()?.to_string();
                Some(ActionType::Kde(comp, short))
            }
            "disabled" | "abort" => Some(ActionType::Abort),
            "lookup" => Some(ActionType::Lookup),
            "toggle-middle-button-windows" => Some(ActionType::ToggleMiddleButtonWindows),
            "toggle-middle-click-paste" => Some(ActionType::ToggleMiddleClickPaste),
            "wheel-slider" => crate::slider::SliderTarget::parse(&arg).map(ActionType::WheelSlider),
            "action-wheel" if !arg.is_empty() => Some(ActionType::OpenActionWheel(arg)),
            _ => None,
        }
    }

    /// Whether this runs in the Gestos GNOME Shell extension, which is optional.
    pub fn needs_gnome_extension(&self) -> bool {
        matches!(self, ActionType::ToggleTileWindows | ActionType::ToggleMiddleButtonWindows)
    }

    /// The one desktop this runs on, named as `get_environment_suffix` names it, or None for an
    /// action that runs on any. GNOME's shortcuts and its tiling are its own, and KDE's are KDE's.
    pub fn only_on_desktop(&self) -> Option<&'static str> {
        match self {
            ActionType::Gnome(_)
            | ActionType::ToggleTileWindows
            | ActionType::ToggleMiddleButtonWindows
            | ActionType::ToggleMiddleClickPaste => Some("gnome"),
            ActionType::Kde(_, _) => Some("kde"),
            ActionType::Mac(_) => Some("macos"),
            _ => None,
        }
    }

    /// The GNOME shortcut key a built-in action runs on GNOME, if it has one.
    pub fn gnome_key(&self) -> Option<&'static str> {
        match self {
            ActionType::Iconify => Some("minimize"),
            ActionType::Kill => Some("close"),
            ActionType::Maximize => Some("maximize"),
            ActionType::Restore => Some("unmaximize"),
            ActionType::ToggleMaximized => Some("toggle-maximized"),
            ActionType::ToggleFullscreen => Some("toggle-fullscreen"),
            ActionType::WorkspaceLeft => Some("switch-to-workspace-left"),
            ActionType::WorkspaceRight => Some("switch-to-workspace-right"),
            ActionType::WorkspaceUp => Some("switch-to-workspace-up"),
            ActionType::WorkspaceDown => Some("switch-to-workspace-down"),
            ActionType::ShowOverview => Some("toggle-overview"),
            ActionType::ShowAppGrid => Some("toggle-application-view"),
            ActionType::ShowDesktop => Some("show-desktop"),
            ActionType::LockScreen => Some("screensaver"),
            ActionType::Terminal => Some("terminal"),
            ActionType::VolumeUp => Some("volume-up"),
            ActionType::VolumeDown => Some("volume-down"),
            ActionType::VolumeMute => Some("volume-mute"),
            ActionType::MediaPlay => Some("play"),
            ActionType::MediaNext => Some("next"),
            ActionType::MediaPrev => Some("previous"),
            ActionType::Www => Some("www"),
            ActionType::Home => Some("home"),
            ActionType::Email => Some("email"),
            ActionType::Search => Some("search"),
            ActionType::Calculator => Some("calculator"),
            ActionType::Logout => Some("logout"),
            ActionType::Screenshot => Some("screenshot"),
            ActionType::ScreenshotWindow => Some("window-screenshot"),
            ActionType::ScreenshotArea => Some("area-screenshot"),
            _ => None,
        }
    }

    /// The icon it's shown with. A template's is the one the template names, if any.
    pub fn get_icon_name(&self) -> std::borrow::Cow<'static, str> {
        if let ActionType::Template(id) = self {
            if let Some(icon) = crate::action_templates::find(id).and_then(|template| template.icon) {
                return icon.into();
            }
        }
        self.own_icon_name().into()
    }

    /// The icon of the kind of action it is, a template's being a keyboard's.
    pub fn own_icon_name(&self) -> &'static str {
        match self {
            ActionType::Execute(_) => "utilities-terminal-symbolic",
            ActionType::Keypress(_) | ActionType::Keyboard(_) | ActionType::Template(_) => "input-keyboard-symbolic",
            ActionType::Gnome(key) => gnome_icon_name(key),
            ActionType::Kde(_, _) | ActionType::Mac(_) => "preferences-system-symbolic",
            ActionType::Lookup => "edit-find-symbolic",
            ActionType::ToggleMiddleButtonWindows => "input-mouse-symbolic",
            ActionType::ToggleMiddleClickPaste => "edit-paste-symbolic",
            ActionType::Iconify => "window-minimize-symbolic",
            ActionType::Kill => "window-close-symbolic",
            ActionType::Maximize | ActionType::ToggleMaximized => "window-maximize-symbolic",
            ActionType::Restore => "window-restore-symbolic",
            ActionType::ToggleFullscreen => "view-fullscreen-symbolic",
            ActionType::ToggleTileWindows => "view-grid-symbolic",
            ActionType::Lower | ActionType::Raise => "window-new-symbolic",
            ActionType::WorkspaceLeft => "go-previous-symbolic",
            ActionType::WorkspaceRight => "go-next-symbolic",
            ActionType::WorkspaceUp => "go-up-symbolic",
            ActionType::WorkspaceDown => "go-down-symbolic",
            ActionType::VolumeUp | ActionType::VolumeDown | ActionType::VolumeMute => {
                "audio-volume-high-symbolic"
            }
            ActionType::MediaPlay | ActionType::MediaNext | ActionType::MediaPrev => {
                "media-playback-start-symbolic"
            }
            ActionType::Terminal => "utilities-terminal-symbolic",
            ActionType::Www => "web-browser-symbolic",
            ActionType::Home => "user-home-symbolic",
            ActionType::OpenFolder(_) => "folder-symbolic",
            ActionType::Email => "mail-unread-symbolic",
            ActionType::Search => "system-search-symbolic",
            ActionType::Calculator => "accessories-calculator-symbolic",
            ActionType::ControlCenter => "preferences-system-symbolic",
            ActionType::LockScreen => "system-lock-screen-symbolic",
            ActionType::Logout => "system-log-out-symbolic",
            ActionType::Screenshot | ActionType::ScreenshotWindow | ActionType::ScreenshotArea => {
                "camera-photo-symbolic"
            }
            ActionType::WheelSlider(crate::slider::SliderTarget::Volume) => "audio-volume-high-symbolic",
            ActionType::WheelSlider(crate::slider::SliderTarget::Brightness) => "display-brightness-symbolic",
            ActionType::OpenActionWheel(_) => "media-optical-symbolic",
            other => other.gnome_key().map_or("system-run-symbolic", gnome_icon_name),
        }
    }

    pub fn get_description(&self) -> String {
        match self {
            ActionType::Iconify => "Minimize Window".to_string(),
            ActionType::Kill => "Close Window".to_string(),
            ActionType::Lower => "Lower Window".to_string(),
            ActionType::Raise => "Raise Window".to_string(),
            ActionType::Maximize => "Maximize Window".to_string(),
            ActionType::Restore => "Restore Window".to_string(),
            ActionType::ToggleMaximized => "Toggle Maximize".to_string(),
            ActionType::Keypress(keys) => format!("Press keys: {}", keys),
            ActionType::Keyboard(steps) => format!("Custom action: {}", describe_steps(steps)),
            ActionType::Template(id) => crate::action_templates::find(id).map_or_else(|| id.clone(), |t| t.name),
            ActionType::Execute(cmd) => format!("Run: {}", short_command(cmd)),
            ActionType::WorkspaceLeft => "Workspace Left".to_string(),
            ActionType::WorkspaceRight => "Workspace Right".to_string(),
            ActionType::WorkspaceUp => "Workspace Up".to_string(),
            ActionType::WorkspaceDown => "Workspace Down".to_string(),
            ActionType::ShowOverview => "Show Overview".to_string(),
            ActionType::ShowAppGrid => "Show App Grid".to_string(),
            ActionType::Click(btn) => format!("Click Button {}", btn.unwrap_or(1)),
            ActionType::ToggleFullscreen => "Toggle Fullscreen".to_string(),
            ActionType::ToggleTileWindows => "Toggle Tile Windows".to_string(),
            ActionType::ShowDesktop => "Show Desktop".to_string(),
            ActionType::LockScreen => "Lock Screen".to_string(),
            ActionType::Terminal => "Open Terminal".to_string(),
            ActionType::VolumeUp => "Volume Up".to_string(),
            ActionType::VolumeDown => "Volume Down".to_string(),
            ActionType::VolumeMute => "Mute Volume".to_string(),
            ActionType::MediaPlay => "Play/Pause Media".to_string(),
            ActionType::MediaNext => "Next Track".to_string(),
            ActionType::MediaPrev => "Previous Track".to_string(),
            ActionType::Www => "Open Web Browser".to_string(),
            ActionType::Home => "Open Home Folder".to_string(),
            ActionType::OpenFolder(location) => format!("Open {}", crate::folders::folder_name(location)),
            ActionType::Email => "Open Email Client".to_string(),
            ActionType::Search => "Search".to_string(),
            ActionType::Calculator => "Open Calculator".to_string(),
            ActionType::ControlCenter => "Open Control Center".to_string(),
            ActionType::Logout => "Log Out".to_string(),
            ActionType::Screenshot => "Take Screenshot".to_string(),
            ActionType::ScreenshotWindow => "Screenshot Window".to_string(),
            ActionType::ScreenshotArea => "Screenshot Area".to_string(),
            ActionType::Gnome(cmd) => format!("GNOME: {}", cmd),
            ActionType::Kde(comp, method) => format!("KDE: {} {}", comp, method),
            ActionType::Mac(key) => mac_action_name(key).map(str::to_string).unwrap_or_else(|| format!("macOS: {key}")),
            ActionType::Abort => "Abort".to_string(),
            ActionType::Lookup => "Look Up Selection".to_string(),
            ActionType::ToggleMiddleButtonWindows => "Toggle Middle Button Window Control".to_string(),
            ActionType::ToggleMiddleClickPaste => "Toggle Middle Click Paste".to_string(),
            ActionType::WheelSlider(target) => format!("Wheel Adjusts {}", target.name()),
            ActionType::OpenActionWheel(id) => {
                crate::action_wheels::wheel_title(&crate::action_wheels::wheel_name(id).unwrap_or_else(|| id.clone()))
            }
        }
    }
}


/// The first line of a configuration file: the version of Gestos that wrote it, for whoever reads
/// the file. Gestos itself doesn't read it back.
fn file_header() -> String {
    format!("# Gestos {} configuration", env!("CARGO_PKG_VERSION"))
}

/// A command as it's shown: a script or program given by its path is named by its file alone,
/// as "/home/me/bin/backup.sh --now" is "backup.sh --now". Web addresses are left whole. Quoted
/// words are taken whole, so a path with spaces in quotes keeps them.
pub fn short_command(command: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut started = false;
    for c in command.trim().chars() {
        match (quote, c) {
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (Some(open), _) if c == open => quote = None,
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
        .iter()
        .map(|word| {
            let name = if word.contains('/') && !word.contains("://") {
                word.trim_end_matches('/').rsplit('/').next().unwrap_or(word)
            } else {
                word
            };
            let name = if name.is_empty() { word.as_str() } else { name };
            if name.chars().any(char::is_whitespace) {
                format!("\"{name}\"")
            } else {
                name.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl std::fmt::Display for ActionType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ActionType::Iconify => write!(f, "iconify"),
            ActionType::Kill => write!(f, "kill"),
            ActionType::Lower => write!(f, "lower"),
            ActionType::Raise => write!(f, "raise"),
            ActionType::Maximize => write!(f, "maximize"),
            ActionType::Restore => write!(f, "restore"),
            ActionType::ToggleMaximized => write!(f, "toggle-maximized"),
            ActionType::Keypress(arg) => write!(f, "keypress {}", arg),
            ActionType::Keyboard(steps) => write!(f, "keyboard {}", format_steps(steps)),
            ActionType::Template(id) => write!(f, "template {}", id),
            ActionType::Execute(command) if command.variables => write!(f, "exec-with-variables {}", command),
            ActionType::Execute(command) => write!(f, "exec {}", command),
            ActionType::WorkspaceLeft => write!(f, "workspace-left"),
            ActionType::WorkspaceRight => write!(f, "workspace-right"),
            ActionType::WorkspaceUp => write!(f, "workspace-up"),
            ActionType::WorkspaceDown => write!(f, "workspace-down"),
            ActionType::ShowOverview => write!(f, "show-overview"),
            ActionType::ShowAppGrid => write!(f, "show-app-grid"),
            ActionType::Click(btn) => {
                if let Some(b) = btn {
                    write!(f, "click {}", b)
                } else {
                    write!(f, "click")
                }
            }
            ActionType::ToggleFullscreen => write!(f, "toggle-fullscreen"),
            ActionType::ToggleTileWindows => write!(f, "toggle-tile-windows"),
            ActionType::ShowDesktop => write!(f, "show-desktop"),
            ActionType::LockScreen => write!(f, "lock-screen"),
            ActionType::Terminal => write!(f, "terminal"),
            ActionType::VolumeUp => write!(f, "volume-up"),
            ActionType::VolumeDown => write!(f, "volume-down"),
            ActionType::VolumeMute => write!(f, "volume-mute"),
            ActionType::MediaPlay => write!(f, "media-play"),
            ActionType::MediaNext => write!(f, "media-next"),
            ActionType::MediaPrev => write!(f, "media-prev"),
            ActionType::Www => write!(f, "www"),
            ActionType::Home => write!(f, "home"),
            ActionType::OpenFolder(location) => write!(f, "open-folder {location}"),
            ActionType::Email => write!(f, "email"),
            ActionType::Search => write!(f, "search"),
            ActionType::Calculator => write!(f, "calculator"),
            ActionType::ControlCenter => write!(f, "control-center"),
            ActionType::Logout => write!(f, "logout"),
            ActionType::Screenshot => write!(f, "screenshot"),
            ActionType::ScreenshotWindow => write!(f, "screenshot-window"),
            ActionType::ScreenshotArea => write!(f, "screenshot-area"),
            ActionType::Gnome(arg) => write!(f, "gnome {}", arg),
            ActionType::Kde(comp, short) => write!(f, "kde {} {}", comp, short),
            ActionType::Mac(key) => write!(f, "mac {key}"),
            ActionType::Abort => write!(f, "abort"),
            ActionType::Lookup => write!(f, "lookup"),
            ActionType::ToggleMiddleButtonWindows => write!(f, "toggle-middle-button-windows"),
            ActionType::ToggleMiddleClickPaste => write!(f, "toggle-middle-click-paste"),
            ActionType::WheelSlider(target) => write!(f, "wheel-slider {}", target.key()),
            ActionType::OpenActionWheel(id) => write!(f, "action-wheel {id}"),
        }
    }
}

/// The icon for a GNOME keybinding key, from the three schemas the editor lists. Directions and
/// numbers share an icon where the icons have no way to tell them apart.
fn gnome_icon_name(key: &str) -> &'static str {
    let key = key.trim_end_matches("-static");
    match key {
        // Windows
        "close" => "window-close-symbolic",
        "minimize" => "window-minimize-symbolic",
        "maximize" | "maximize-horizontally" | "maximize-vertically" | "toggle-maximized" => {
            "window-maximize-symbolic"
        }
        "unmaximize" => "window-restore-symbolic",
        "toggle-fullscreen" => "view-fullscreen-symbolic",
        "activate-window-menu" => "open-menu-symbolic",
        "begin-move" => "go-jump-symbolic",
        "begin-resize" => "zoom-fit-best-symbolic",
        "always-on-top" | "toggle-above" | "raise" | "raise-or-lower" => "go-top-symbolic",
        "lower" => "go-bottom-symbolic",
        "toggle-on-all-workspaces" => "view-pin-symbolic",
        "show-desktop" => "user-desktop-symbolic",
        // Moving windows
        "move-to-side-n" => "go-up-symbolic",
        "move-to-side-s" => "go-down-symbolic",
        "move-to-side-e" => "go-next-symbolic",
        "move-to-side-w" => "go-previous-symbolic",
        "toggle-tiled-left" => "view-dual-symbolic",
        "toggle-tiled-right" => "view-dual-symbolic",
        "move-to-center" => "format-justify-center-symbolic",
        _ if key.starts_with("move-to-corner-") => "go-jump-symbolic",
        _ if key.starts_with("move-to-monitor-") => "video-joined-displays-symbolic",
        _ if key.starts_with("move-to-workspace-") => "send-to-symbolic",
        // Switching
        "switch-to-workspace-left" => "go-previous-symbolic",
        "switch-to-workspace-right" => "go-next-symbolic",
        "switch-to-workspace-up" | "shift-overview-up" => "go-up-symbolic",
        "switch-to-workspace-down" | "shift-overview-down" => "go-down-symbolic",
        _ if key.starts_with("switch-to-workspace-") => "preferences-desktop-multitasking-symbolic",
        _ if key.starts_with("switch-windows") || key.starts_with("cycle-windows") => {
            "focus-windows-symbolic"
        }
        _ if key.starts_with("switch-group") || key.starts_with("cycle-group") => {
            "focus-windows-symbolic"
        }
        _ if key.starts_with("switch-panels") || key.starts_with("cycle-panels") => {
            "focus-top-bar-symbolic"
        }
        _ if key.starts_with("switch-applications") || key.starts_with("switch-to-application-") => {
            "view-app-grid-symbolic"
        }
        _ if key.starts_with("switch-input-source") => "preferences-desktop-locale-symbolic",
        _ if key.starts_with("open-new-window-application-") => "window-new-symbolic",
        // Shell
        "toggle-application-view" => "view-app-grid-symbolic",
        "toggle-overview" => "view-grid-symbolic",
        "toggle-quick-settings" => "emblem-system-symbolic",
        "toggle-message-tray" | "focus-active-notification" => {
            "preferences-system-notifications-symbolic"
        }
        "panel-main-menu" => "start-here-symbolic",
        "panel-run-dialog" => "system-run-symbolic",
        "set-spew-mark" => "dialog-information-symbolic",
        "screenshot" | "screenshot-window" | "window-screenshot" | "area-screenshot"
        | "show-screenshot-ui" => "camera-photo-symbolic",
        "show-screen-recording-ui" => "media-record-symbolic",
        _ if key.starts_with("screen-brightness-") => "display-brightness-symbolic",
        // Sound and media
        _ if key.starts_with("volume-up") => "audio-volume-high-symbolic",
        _ if key.starts_with("volume-down") => "audio-volume-low-symbolic",
        _ if key.starts_with("volume-mute") => "audio-volume-muted-symbolic",
        "mic-mute" => "microphone-sensitivity-muted-symbolic",
        "media" => "multimedia-player-symbolic",
        "play" => "media-playback-start-symbolic",
        "pause" => "media-playback-pause-symbolic",
        "stop" => "media-playback-stop-symbolic",
        "next" => "media-skip-forward-symbolic",
        "previous" => "media-skip-backward-symbolic",
        "playback-forward" => "media-seek-forward-symbolic",
        "playback-rewind" => "media-seek-backward-symbolic",
        "playback-random" => "media-playlist-shuffle-symbolic",
        "playback-repeat" => "media-playlist-repeat-symbolic",
        "eject" => "media-eject-symbolic",
        // Session and power
        "logout" => "system-log-out-symbolic",
        "screensaver" => "system-lock-screen-symbolic",
        "power" | "shutdown" => "system-shutdown-symbolic",
        "reboot" => "system-reboot-symbolic",
        "suspend" => "weather-clear-night-symbolic",
        "hibernate" => "drive-harddisk-symbolic",
        "battery-status" => "battery-level-100-symbolic",
        // Hardware
        "rfkill" => "airplane-mode-symbolic",
        "rfkill-bluetooth" => "bluetooth-active-symbolic",
        "rotate-video-lock" => "rotation-locked-symbolic",
        "touchpad-off" => "touchpad-disabled-symbolic",
        "touchpad-on" | "touchpad-toggle" => "input-touchpad-symbolic",
        _ if key.starts_with("keyboard-brightness-") => "keyboard-brightness-symbolic",
        // Accessibility
        "screenreader" | "toggle-contrast" => "preferences-desktop-accessibility-symbolic",
        "on-screen-keyboard" => "preferences-desktop-keyboard-symbolic",
        "increase-text-size" | "decrease-text-size" => "preferences-desktop-font-symbolic",
        "magnifier" => "zoom-fit-best-symbolic",
        "magnifier-zoom-in" => "zoom-in-symbolic",
        "magnifier-zoom-out" => "zoom-out-symbolic",
        // Applications
        "terminal" => "utilities-terminal-symbolic",
        "www" => "web-browser-symbolic",
        "home" => "user-home-symbolic",
        "email" => "mail-unread-symbolic",
        "search" => "system-search-symbolic",
        "calculator" => "accessories-calculator-symbolic",
        "help" => "help-browser-symbolic",
        _ => "preferences-system-symbolic",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ActionsVecOrString {
    Single(String),
    Multiple(Vec<String>),
}

impl ActionsVecOrString {
    pub fn to_actions(&self) -> Vec<ActionType> {
        match self {
            ActionsVecOrString::Single(s) => ActionType::from_string(s).into_iter().collect(),
            ActionsVecOrString::Multiple(v) => v
                .iter()
                .filter_map(|s| ActionType::from_string(s))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GestureConfig {
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifiers: Option<String>,
    #[serde(rename = "move")]
    pub movement_expr: Option<String>,
    /// The apps the gesture works in, by their desktop file ID. With none, it works in all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    #[serde(rename = "do")]
    pub action_expr: ActionsVecOrString,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct YamlConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global: Option<serde_yaml::Mapping>,
    /// The mouse button gestures are drawn with, numbered as in `gestosd --button`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<i32>,
    /// Whether clicking left while right is held shows the overview.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overview_click: bool,
    /// Whether the middle button moves the window under the pointer by dragging, and resizes it by
    /// scrolling. It was called `wheel_resize` while it only resized by dragging.
    #[serde(default, alias = "wheel_resize", skip_serializing_if = "std::ops::Not::not")]
    pub middle_button_windows: bool,
    /// Whether the window under the pointer where a gesture starts becomes active before its
    /// action runs, so the action applies to it. Only written when it's on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub act_on_window_under_pointer: bool,
    /// Whether a gesture's path is drawn on screen, where Gestos draws it itself. Only written
    /// when it's off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_path: Option<bool>,
    /// The IDs of the action templates turned off, which aren't offered for new gestures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_templates: Vec<String>,
    /// The user's own action templates, imported, by ID, each as its file's text.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub action_templates: std::collections::BTreeMap<String, String>,
    /// The IDs of the programs turned on, which show with the apps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub programs_on: Vec<String>,
    /// The shortcuts, commands and advanced actions the user made, offered with a gesture or not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_actions: Vec<OwnAction>,
    /// The user's own programs, imported, by ID, each as its text.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub own_programs: std::collections::BTreeMap<String, String>,
    /// The apps where gestures are paused, by their IDs, as gestures name them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gestures_paused: Vec<String>,
    /// The input devices the user turned on or off for gestures, by `mice::InputNode::id`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub devices: std::collections::BTreeMap<String, bool>,
    /// Experimental: what moving the mouse adjusts while a key is held, `volume` or `brightness`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_slider: Option<String>,
    /// The keys held for it, like `capslock`, `fn` or `ctrl+alt`, if not the system's usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_slider_key: Option<String>,
    /// The user's changes to Gestos's action wheels, and their own wheels.
    #[serde(default, skip_serializing_if = "crate::action_wheels::WheelSettings::is_empty")]
    pub action_wheels: crate::action_wheels::WheelSettings,
}

/// A shortcut, command or advanced action the user made, offered as an action until it has a
/// gesture.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnAction {
    /// The action, written as a gesture's is.
    #[serde(rename = "do")]
    pub action: String,
    /// The name the user gave it, if any.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The apps it's for. With none, it's for all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Gesture {
    pub id: String,
    pub name: String,
    pub raw_movement: String,
    pub points: Vec<Point2D>,
    pub actions: Vec<ActionType>,
    pub is_custom: bool,
    pub is_modified: bool,
    pub is_deleted: bool,
    pub modifiers: Modifiers,
    /// The apps it works in, by their desktop file ID, like `org.mozilla.firefox`. With none, it
    /// works in all of them.
    pub apps: Vec<String>,
}

impl Gesture {
    /// The desktop one of its actions only runs on, when that isn't the one in use.
    pub fn needs_other_desktop(&self) -> Option<&'static str> {
        // macOS isn't one of the environments that name a configuration file of its own, as
        // gestos.yaml is the Mac's.
        let here = if cfg!(target_os = "macos") { Some("macos") } else { get_environment_suffix() };
        self.actions
            .iter()
            .filter_map(ActionType::only_on_desktop)
            .find(|desktop| Some(*desktop) != here)
    }

    /// Whether it works in the app that has focus, if that's known. One limited to some apps only
    /// works when one of them is known to have it.
    pub fn works_in(&self, app: Option<&str>) -> bool {
        self.apps.is_empty() || app.is_some_and(|app| self.apps.iter().any(|a| a == app))
    }

    /// What the gesture does, for showing below its name. Desktop actions are left out, because
    /// all there is to say about them is an internal key, and their name already says it.
    pub fn action_description(&self) -> String {
        self.actions
            .iter()
            .filter(|action| !matches!(action, ActionType::Gnome(_) | ActionType::Kde(_, _)))
            .map(|action| action.get_description())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone)]
pub struct Configuration {
    pub gestures: Vec<Gesture>,
    pub user_config_path: PathBuf,
    /// The mouse button gestures are drawn with, if not the right one.
    pub button: Option<i32>,
    /// Whether clicking left while right is held shows the overview, instead of drawing.
    pub overview_click: bool,
    /// Whether the middle button moves the window under the pointer by dragging, and resizes it by
    /// scrolling.
    pub middle_button_windows: bool,
    /// Whether the window under the pointer where a gesture starts becomes active before its
    /// action runs, rather than the action applying to the window that was active.
    pub act_on_window_under_pointer: bool,
    /// Whether a gesture's path is drawn on screen, on X11. GNOME's extension has its own setting.
    pub show_path: bool,
    /// The IDs of the action templates turned off, which aren't offered for new gestures. Gestures
    /// made from one still run it.
    pub disabled_templates: Vec<String>,
    /// The user's own action templates, imported, by ID, each as its file's text. They take the
    /// place of those that come with Gestos with the same ID.
    pub action_templates: std::collections::BTreeMap<String, String>,
    /// The IDs of the programs turned on, which show with the apps, and that windows are told
    /// apart by. Those that come with Gestos are off until they're here.
    pub programs_on: Vec<String>,
    /// The shortcuts, commands and advanced actions the user made, offered with a gesture or not.
    pub own_actions: Vec<OwnAction>,
    /// The user's own programs, imported, by ID, each as its text. They take the place of those
    /// that come with Gestos with the same ID.
    pub own_programs: std::collections::BTreeMap<String, String>,
    /// The apps where gestures are paused, as an exception, by their IDs, as gestures name them.
    /// In one, gestures don't run, and the button that draws them works as it would without
    /// Gestos.
    pub gestures_paused: Vec<String>,
    /// The input devices the user turned on or off for gestures, by `mice::InputNode::id`. Linux
    /// only: a Mac doesn't tell devices apart.
    pub devices: std::collections::BTreeMap<String, bool>,
    /// Experimental: what moving the mouse adjusts while the slider key is held. None is off.
    pub key_slider: Option<crate::slider::SliderTarget>,
    /// The keys held for it, as the configuration names them. None is the system's usual one.
    pub key_slider_key: Option<String>,
    /// The user's changes to Gestos's action wheels, and their own wheels.
    pub action_wheels: crate::action_wheels::WheelSettings,
}

impl Configuration {
    /// Makes its action templates and programs the ones windows and gestures are looked up in.
    fn share_own(&self) {
        crate::action_templates::set_own(&self.action_templates);
        crate::action_wheels::set_current(&self.action_wheels);
        // Programs are told by their windows' classes and environment, which only Linux has.
        // macOS keeps them in the configuration, unused.
        #[cfg(target_os = "linux")]
        crate::programs::set_from_config(&self.own_programs, &self.programs_on);
    }
}

pub fn parse_points(expr: &str) -> Vec<Point2D> {
    let mut points = Vec::new();
    for token in expr.split_whitespace() {
        let mut coords = token.split(',');
        if let (Some(x_str), Some(y_str)) = (coords.next(), coords.next()) {
            if let (Ok(x), Ok(y)) = (x_str.parse::<f64>(), y_str.parse::<f64>()) {
                points.push(Point2D { x, y });
            }
        }
    }
    points
}

/// The name of one of macOS's own actions, by its key, as the Mac app offers it: as macOS names
/// the command, as Window ▸ Move & Resize has Center and the halves.
pub fn mac_action_name(key: &str) -> Option<&'static str> {
    Some(match key {
        "center-window" => "Center",
        "left-half" => "Left Half",
        "right-half" => "Right Half",
        "top-half" => "Top Half",
        "bottom-half" => "Bottom Half",
        "arrange-left-right" => "Arrange Left and Right",
        "arrange-right-left" => "Arrange Right and Left",
        "arrange-top-bottom" => "Arrange Top and Bottom",
        "arrange-bottom-top" => "Arrange Bottom and Top",
        "arrange-left-quarters" => "Arrange Left and Quarters",
        "arrange-right-quarters" => "Arrange Right and Quarters",
        "arrange-top-quarters" => "Arrange Top and Quarters",
        "arrange-bottom-quarters" => "Arrange Bottom and Quarters",
        "previous-size" => "Return to Previous Size",
        "next-display" => "Move Window to Next Display",
        "sleep" => "Sleep",
        "sleep-display" => "Turn Off Display",
        "screen-saver" => "Start Screen Saver",
        "brightness-up" => "Brightness Up",
        "brightness-down" => "Brightness Down",
        "keyboard-brightness-up" => "Keyboard Brightness Up",
        "keyboard-brightness-down" => "Keyboard Brightness Down",
        "toggle-microphone" => "Toggle Microphone",
        "screenshot-options" => "Screenshot Options",
        _ => return None,
    })
}

pub fn get_environment_suffix() -> Option<&'static str> {
    if std::env::var("SWAYSOCK").is_ok() {
        return Some("sway");
    }
    if std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok() {
        return Some("hyprland");
    }
    if let Ok(desktop) = std::env::var("XDG_CURRENT_DESKTOP") {
        if desktop.contains("GNOME") || desktop.contains("gnome") || desktop.contains("Ubuntu") {
            return Some("gnome");
        }
        if desktop.contains("KDE") || desktop.contains("kde") {
            return Some("kde");
        }
        if desktop.contains("XFCE") || desktop.contains("xfce") {
            return Some("xfce");
        }
    }
    None
}

/// A desktop that doesn't run autostart entries by itself: its name, its config file, and the
/// line that starts the daemon from there.
pub fn manual_autostart_for(
    environment: Option<&str>,
) -> Option<(&'static str, &'static str, &'static str)> {
    match environment {
        Some("sway") => Some(("Sway", "~/.config/sway/config", "exec gestosd")),
        Some("hyprland") => Some((
            "Hyprland",
            "~/.config/hypr/hyprland.conf",
            "exec-once = gestosd",
        )),
        _ => None,
    }
}

pub fn get_dbus_name() -> String {
    "io.github.deters.Gestos.Daemon".to_string()
}

/// The mark the user leaves by turning mouse gestures off in Settings, which keeps them off,
/// at login too, until a button is picked again.
pub fn turned_off_path() -> PathBuf {
    config_home().join("gestos").join("stopped_by_user")
}

pub fn config_home() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        PathBuf::from(xdg)
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".config")
    } else {
        PathBuf::from(".")
    }
}

/// The autostart folder this project has always written to, which ignores XDG_CONFIG_HOME.
pub fn autostart_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(|home| PathBuf::from(home).join(".config").join("autostart"))
}

/// The daemon's autostart entry, for a command line such as `gestosd -b 8`.
pub fn daemon_autostart_entry() -> &'static str {
    "[Desktop Entry]\n\
     Type=Application\n\
     Name=Gestos Daemon\n\
     Comment=Gesture recognition daemon\n\
     Exec=gestosd\n\
     Icon=gestos\n\
     Terminal=false\n\
     X-GNOME-Autostart-enabled=true\n"
}

/// Rewrites an old autostart entry for the new binary, keeping any custom arguments.
fn migrate_autostart_entry(old: &str) -> String {
    let mut lines: Vec<String> = old
        .lines()
        .map(|line| {
            if line.starts_with("Exec=") {
                line.replace("mygestures", "gestosd")
            } else if line.starts_with("Icon=") {
                line.replace("mygestures", "gestos")
            } else {
                line.replace("MyGestures", "Gestos")
            }
        })
        .collect();
    lines.push(String::new());
    lines.join("\n")
}

/// Carries a MyGestures setup over to Gestos, once, for an upgrading user. The old config is
/// copied rather than moved so that going back to the old version still works. Files that
/// already exist are never overwritten.
pub fn migrate_legacy_user_files(config_home: &Path, autostart_dir: Option<&Path>) {
    let new_dir = config_home.join("gestos");
    if let Ok(entries) = fs::read_dir(config_home.join("mygestures")) {
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().replacen("mygestures", "gestos", 1);
            let target = new_dir.join(&name);
            if target.exists() {
                continue;
            }
            let copied = fs::create_dir_all(&new_dir)
                .and_then(|_| fs::copy(entry.path(), &target).map(|_| ()));
            match copied {
                Ok(()) => println!("Migrated configuration to {}", target.display()),
                Err(e) => eprintln!("Failed to migrate {}: {}", entry.path().display(), e),
            }
        }
    }

    let Some(autostart_dir) = autostart_dir else {
        return;
    };
    let old_entry = autostart_dir.join("mygestures.desktop");
    let new_entry = autostart_dir.join("gestosd.desktop");
    if let Ok(old) = fs::read_to_string(&old_entry) {
        let written = new_entry.exists()
            || fs::write(&new_entry, migrate_autostart_entry(&old)).is_ok();
        if written {
            let _ = fs::remove_file(&old_entry);
        }
    }
}

pub fn get_default_config_path() -> PathBuf {
    let dir = config_home().join("gestos");
    if let Some(suffix) = get_environment_suffix() {
        dir.join(format!("gestos_{}.yaml", suffix))
    } else {
        dir.join("gestos.yaml")
    }
}

/// Copies a configuration that can't be read to "<name>.broken" beside it, before anything can
/// be saved over it. The copy there already is kept if it's another one, with the time added to
/// this one's name. Nothing new is copied if it's the same. Gives the copy made, if one was.
fn keep_broken_copy(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let content = fs::read(path)?;
    let mut copy = path.as_os_str().to_owned();
    copy.push(".broken");
    let mut copy = PathBuf::from(copy);
    if let Ok(kept) = fs::read(&copy) {
        if kept == content {
            return Ok(None);
        }
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let mut named = copy.into_os_string();
        named.push(format!("-{seconds}"));
        copy = PathBuf::from(named);
    }
    write_new_private_file(&copy, &content)?;
    Ok(Some(copy))
}

/// The gestures file a new user starts with: no gestures.
pub fn empty_config_text() -> String {
    format!(
        "{}\n#\n# Gestos starts with no gestures. Create yours in the Gestos app, or add them here.\nglobal:\n",
        file_header()
    )
}

/// Makes the user's gestures file, with no gestures, unless there is one already, which is the
/// user's. A gestures file left in a system folder by an older Gestos, such as
/// /usr/share/gestos/gestos.yaml, is not copied, because those files had gestures in them.
pub fn initialize_user_config_if_missing() -> std::io::Result<PathBuf> {
    let user_path = get_default_config_path();
    if user_path.exists() {
        return Ok(user_path);
    }
    if let Some(parent) = user_path.parent() {
        fs::create_dir_all(parent)?;
    }
    match write_new_private_file(&user_path, empty_config_text().as_bytes()) {
        Ok(()) => println!("Initialized empty user configuration at: {}", user_path.display()),
        // Made at the same time by another part of Gestos.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    Ok(user_path)
}

/// Why a config file can't be trusted, if so. Its gestures can run commands as this user, so
/// nobody else may be able to change it, or replace it through a folder on the way to it. The
/// system's own account owning something is fine, since that account could do anything anyway.
fn config_permission_problem(
    path: &Path,
    file: &fs::Metadata,
    folders: &[fs::Metadata],
    uid: u32,
) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let display = path.display();
    if file.uid() != uid && file.uid() != 0 {
        return Some(format!("Refusing to use {display}: it belongs to another user."));
    }
    if file.mode() & 0o022 != 0 {
        return Some(format!(
            "Refusing to use {display}: other users can change it. To fix this, run: chmod go-w {display}"
        ));
    }
    for folder in folders {
        if folder.uid() != uid && folder.uid() != 0 {
            return Some(format!(
                "Refusing to use {display}: a folder on the way to it belongs to another user."
            ));
        }
        // The sticky bit keeps others from replacing a file they don't own, as in /tmp.
        if folder.mode() & 0o002 != 0 && folder.mode() & 0o1000 == 0 {
            return Some(format!(
                "Refusing to use {display}: any user can change a folder on the way to it."
            ));
        }
    }
    None
}

/// Every folder on the way to a config: through the name it was given, which can be a symlink,
/// and to the file itself.
fn folders_leading_to(path: &Path, target: &Path) -> Vec<fs::Metadata> {
    let given = std::env::current_dir()
        .map(|current| current.join(path))
        .unwrap_or_else(|_| path.to_path_buf());
    given
        .ancestors()
        .skip(1)
        .chain(target.ancestors().skip(1))
        .filter_map(|folder| fs::metadata(folder).ok())
        .collect()
}

/// Gives `file` the permissions of `source`, without letting others write to it, which would make
/// the daemon refuse it. A umask like 002 would otherwise allow that.
fn keep_private_from_other_users(source: &Path, file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(source)?.permissions().mode();
    fs::set_permissions(file, fs::Permissions::from_mode(mode & !0o022))
}

/// Writes a config that doesn't exist yet, readable only by this user, as its commands can hold
/// passwords or other private things. A config that exists keeps its permissions when saved.
fn write_new_private_file(path: &Path, content: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(content)
}

/// For a config that arrived from elsewhere, such as an import, whose permissions came with it.
pub fn remove_write_access_for_others(path: &Path) -> std::io::Result<()> {
    keep_private_from_other_users(path, path)
}

impl Configuration {
    /// The commands its gestures run, as Run Command or an advanced action's steps, each once.
    pub fn commands(&self) -> Vec<String> {
        let mut commands: Vec<String> = Vec::new();
        // The user's own action templates' too, as gestures made from them run them.
        for text in self.action_templates.values() {
            let Ok(template) = crate::action_templates::from_text(text) else { continue };
            for step in template.steps {
                if let crate::key_steps::KeyStep::Run(command) = step {
                    if !command.text.trim().is_empty() && !commands.contains(&command.text) {
                        commands.push(command.text);
                    }
                }
            }
        }
        let own: Vec<ActionType> = self.own_actions.iter().filter_map(|own| ActionType::from_string(&own.action)).collect();
        let in_gestures = self.gestures.iter().filter(|g| !g.is_deleted).flat_map(|g| &g.actions);
        for action in in_gestures.chain(&own) {
            let run: Vec<&String> = match action {
                ActionType::Execute(command) => vec![&command.text],
                ActionType::Keyboard(steps) => steps
                    .iter()
                    .filter_map(|step| match step {
                        crate::key_steps::KeyStep::Run(command) => Some(&command.text),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            for command in run {
                if !command.trim().is_empty() && !commands.contains(command) {
                    commands.push(command.clone());
                }
            }
        }
        commands
    }

    /// Loads a config whose gestures are going to run, which needs it to be safe from other users.
    pub fn load_trusted<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let path = path.as_ref();
        let unreadable = |e: std::io::Error| format!("Could not read {}: {}", path.display(), e);
        let target = fs::canonicalize(path).map_err(unreadable)?;
        let file = fs::metadata(&target).map_err(unreadable)?;
        let folders = folders_leading_to(path, &target);
        let uid = unsafe { libc::getuid() };
        if let Some(problem) = config_permission_problem(path, &file, &folders, uid) {
            return Err(problem);
        }
        let config = Self::load_from_file(path)
            .ok_or_else(|| format!("Failed to load config from: {}", path.display()))?;
        config.share_own();
        Ok(config)
    }

    pub fn load_from_defaults() -> Self {
        let user_path = get_default_config_path();
        let mut config = Configuration {
            gestures: Vec::new(),
            user_config_path: user_path.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };

        if user_path.exists() {
            let read = fs::read_to_string(&user_path);
            let parsed = read.as_ref().is_ok_and(|content| config.parse_and_merge(content, true));
            // What's shown then has none of the user's gestures, and the next change saved would
            // replace the file with that. A copy keeps them, to fix and put back.
            if !parsed {
                match keep_broken_copy(&user_path) {
                    Ok(Some(copy)) => eprintln!(
                        "Couldn't read the gestures in {}. They're kept in {}.",
                        user_path.display(),
                        copy.display()
                    ),
                    Ok(None) => {}
                    Err(e) => eprintln!("Couldn't keep a copy of {}, which can't be read: {e}", user_path.display()),
                }
            }
        }
        config.share_own();
        config
    }

    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Option<Self> {
        let content = fs::read_to_string(path.as_ref()).ok()?;
        let mut config = Configuration {
            gestures: Vec::new(),
            user_config_path: path.as_ref().to_path_buf(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.parse_and_merge(&content, true).then_some(config)
    }

    fn parse_and_merge(&mut self, content: &str, is_user: bool) -> bool {
        let parsed: YamlConfig = match serde_yaml::from_str(content) {
            Ok(c) => c,
            Err(e) => {
                log::error!("YAML parse error: {}", e);
                return false;
            }
        };

        self.button = parsed.button;
        self.overview_click = parsed.overview_click;
        self.middle_button_windows = parsed.middle_button_windows;
        self.act_on_window_under_pointer = parsed.act_on_window_under_pointer;
        self.show_path = parsed.show_path.unwrap_or(true);
        self.disabled_templates = parsed.disabled_templates;
        self.action_templates = parsed.action_templates;
        self.programs_on = parsed.programs_on;
        self.own_actions = parsed.own_actions;
        self.own_programs = parsed.own_programs;
        self.gestures_paused = parsed.gestures_paused;
        self.devices = parsed.devices;
        self.key_slider = parsed.key_slider.as_deref().and_then(crate::slider::SliderTarget::parse);
        self.key_slider_key = parsed.key_slider_key;
        self.action_wheels = parsed.action_wheels;

        if let Some(global) = parsed.global {
            for (key, val) in global {
                let name = match key.as_str() {
                    Some(s) => s.to_string(),
                    None => continue,
                };
                let gest_cfg: GestureConfig = match serde_yaml::from_value(val) {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        log::warn!("Failed to parse gesture config for {}: {}", name, e);
                        continue;
                    }
                };
                let mut actions = gest_cfg.action_expr.to_actions();
                // A gesture does one thing. A list is still read, so that an older config loads.
                if actions.len() > 1 {
                    eprintln!(
                        "Gesture '{}' lists {} actions. Only the first one is used.",
                        name,
                        actions.len()
                    );
                    actions.truncate(1);
                }
                let is_abort = actions.contains(&ActionType::Abort);
                let raw_movement = gest_cfg
                    .movement_expr
                    .unwrap_or_else(|| "0,0 0,0".to_string());
                let points = parse_points(&raw_movement);
                let modifiers = gest_cfg
                    .modifiers
                    .as_deref()
                    .map(Modifiers::parse)
                    .unwrap_or_default();

                let matched_pos = if let Some(ref id) = gest_cfg.id {
                    self.gestures.iter().position(|g| &g.id == id)
                } else {
                    self.gestures.iter().position(|g| g.name == name)
                };

                if let Some(pos) = matched_pos {
                    let existing = &mut self.gestures[pos];
                    if is_user {
                        existing.is_modified = true;
                    }
                    if let Some(ref id) = gest_cfg.id {
                        existing.id = id.clone();
                    }
                    existing.name = name;
                    existing.raw_movement = raw_movement;
                    existing.points = points;
                    existing.actions = actions;
                    existing.is_deleted = is_abort;
                    existing.modifiers = modifiers;
                    existing.apps = gest_cfg.apps;
                } else {
                    let id = gest_cfg.id.clone().unwrap_or_else(|| {
                        if is_user {
                            generate_unique_id()
                        } else {
                            slugify(&name)
                        }
                    });
                    self.gestures.push(Gesture {
                        id,
                        name,
                        raw_movement,
                        points,
                        actions,
                        is_custom: is_user,
                        is_modified: false,
                        is_deleted: is_abort,
                        modifiers,
                        apps: gest_cfg.apps,
                    });
                }
            }
        }

        true
    }

    /// Makes each gesture for several apps one gesture per app, as a gesture is either for one app
    /// or for all of them. Each copy is named for its app, as names are how gestures are kept
    /// apart: "Back (Files)". Whether any was split, to save it so.
    pub fn split_gestures_for_several_apps(&mut self, app_name: impl Fn(&str) -> String) -> bool {
        let mut split = false;
        let mut gestures = Vec::with_capacity(self.gestures.len());
        for gesture in std::mem::take(&mut self.gestures) {
            if gesture.apps.len() < 2 || gesture.is_deleted {
                gestures.push(gesture);
                continue;
            }
            split = true;
            for app in &gesture.apps {
                let mut copy = gesture.clone();
                copy.id = generate_unique_id();
                copy.apps = vec![app.clone()];
                copy.name = format!("{} ({})", gesture.name, app_name(app));
                gestures.push(copy);
            }
        }
        self.gestures = gestures;
        split
    }

    /// Whether any gesture needs a modifier held, which is the only reason to open keyboards.
    /// The keys held for the mouse to adjust a level, by name, when that's on: the ones named, or
    /// the system's usual one.
    pub fn key_slider_keys(&self) -> Option<Vec<&'static str>> {
        self.key_slider?;
        let usual = if cfg!(target_os = "macos") {
            crate::slider::MAC_DEFAULT_KEY
        } else {
            crate::slider::LINUX_DEFAULT_KEY
        };
        let keys = crate::slider::parse_keys(self.key_slider_key.as_deref().unwrap_or(usual));
        Some(if keys.is_empty() { crate::slider::parse_keys(usual) } else { keys })
    }

    pub fn uses_modifiers(&self) -> bool {
        self.gestures
            .iter()
            .any(|gesture| !gesture.is_deleted && !gesture.modifiers.is_empty())
    }

    fn to_yaml(&self) -> Result<String, serde_yaml::Error> {
        let mut global = serde_yaml::Mapping::new();
        for g in &self.gestures {
            let action_expr = match g.actions.first() {
                Some(action) => ActionsVecOrString::Single(action.to_string()),
                None => ActionsVecOrString::Multiple(Vec::new()),
            };
            let entry = GestureConfig {
                id: Some(g.id.clone()),
                modifiers: (!g.modifiers.is_empty()).then(|| g.modifiers.to_string()),
                movement_expr: Some(g.raw_movement.clone()),
                apps: g.apps.clone(),
                action_expr,
            };
            global.insert(g.name.clone().into(), serde_yaml::to_value(entry)?);
        }
        let yaml = YamlConfig {
            global: (!global.is_empty()).then_some(global),
            button: self.button,
            overview_click: self.overview_click,
            middle_button_windows: self.middle_button_windows,
            act_on_window_under_pointer: self.act_on_window_under_pointer,
            show_path: (!self.show_path).then_some(false),
            disabled_templates: self.disabled_templates.clone(),
            action_templates: self.action_templates.clone(),
            programs_on: self.programs_on.clone(),
            own_actions: self.own_actions.clone(),
            own_programs: self.own_programs.clone(),
            gestures_paused: self.gestures_paused.clone(),
            devices: self.devices.clone(),
            key_slider: self.key_slider.map(|target| target.key().to_string()),
            key_slider_key: self.key_slider_key.clone(),
            action_wheels: self.action_wheels.clone(),
        };
        Ok(format!("{}\n\n{}", file_header(), serde_yaml::to_string(&yaml)?))
    }

    /// Replaces the file in one step, so a daemon reloading at the same moment never reads a
    /// partial config. A symlinked config stays a symlink, and existing permissions are kept.
    pub fn save_to_file(&self) -> std::io::Result<()> {
        if let Some(parent) = self.user_config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = self.to_yaml().map_err(std::io::Error::other)?;

        let target =
            fs::canonicalize(&self.user_config_path).unwrap_or(self.user_config_path.clone());
        let mut temp_name = target.clone().into_os_string();
        temp_name.push(format!(".{}.tmp", std::process::id()));
        let temp_path = PathBuf::from(temp_name);

        // One left by a process that had this ID and stopped while saving.
        let _ = fs::remove_file(&temp_path);
        let result = write_new_private_file(&temp_path, content.as_bytes())
            .and_then(|_| {
                if target.exists() {
                    keep_private_from_other_users(&target, &temp_path)
                } else {
                    Ok(())
                }
            })
            .and_then(|_| fs::rename(&temp_path, &target));
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        } else {
            self.share_own();
        }
        result
    }
}

pub fn generate_unique_id() -> String {
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let mut bytes = [0u8; 8];
        if file.read_exact(&mut bytes).is_ok() {
            return bytes.iter().map(|b| format!("{:02x}", b)).collect();
        }
    }
    use std::time::{SystemTime, UNIX_EPOCH};
    let start = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:x}", start)
}

fn slugify(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configuration_that_cant_be_read_is_copied_once() {
        let dir = std::env::temp_dir().join(format!("gestos-broken-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gestos.yaml");
        fs::write(&path, "global: [unclosed").unwrap();

        let copy = keep_broken_copy(&path).unwrap().expect("a copy");
        assert_eq!(copy, dir.join("gestos.yaml.broken"));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "global: [unclosed");
        // The same file again isn't copied again.
        assert_eq!(keep_broken_copy(&path).unwrap(), None);
        // Another one is, and the first copy stays.
        fs::write(&path, "global: {").unwrap();
        let second = keep_broken_copy(&path).unwrap().expect("a second copy");
        assert_ne!(second, copy);
        assert_eq!(fs::read_to_string(&copy).unwrap(), "global: [unclosed");
        assert_eq!(fs::read_to_string(&second).unwrap(), "global: {");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_actions_on_the_active_app_make_the_window_under_the_pointer_active() {
        use crate::key_steps::KeyStep;
        assert!(ActionType::Kill.acts_on_active_app());
        assert!(ActionType::Keypress("Control+C".into()).acts_on_active_app());
        assert!(ActionType::Gnome("move-to-workspace-left".into()).acts_on_active_app());
        assert!(ActionType::Mac("left-half".into()).acts_on_active_app());
        assert!(!ActionType::VolumeUp.acts_on_active_app());
        assert!(!ActionType::Gnome("volume-up".into()).acts_on_active_app());
        assert!(!ActionType::Mac("sleep".into()).acts_on_active_app());
        assert!(!ActionType::OpenFolder("/tmp".into()).acts_on_active_app());
        assert!(!ActionType::Execute(ShellCommand::new("ls", false)).acts_on_active_app());
        assert!(ActionType::Execute(ShellCommand::new("echo $SELECTION", true)).acts_on_active_app());
        // Keys pressed after opening an app go to that app.
        let open_then_press = vec![KeyStep::Open("org.gnome.Nautilus".into()), KeyStep::Press("Control+L".into())];
        assert!(!ActionType::Keyboard(open_then_press).acts_on_active_app());
        assert!(ActionType::Keyboard(vec![KeyStep::Press("Control+L".into())]).acts_on_active_app());
    }

    struct TempConfig(PathBuf);

    impl TempConfig {
        fn new(test_name: &str, content: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "gestos-{}-{}.yaml",
                test_name,
                std::process::id()
            ));
            fs::write(&path, content).unwrap();
            TempConfig(path)
        }
    }

    impl Drop for TempConfig {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(test_name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "gestos-migrate-{}-{}",
                test_name,
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("mygestures")).unwrap();
            fs::create_dir_all(path.join("autostart")).unwrap();
            TempDir(path)
        }

        fn migrate(&self) {
            migrate_legacy_user_files(&self.0, Some(&self.0.join("autostart")));
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn desktop_actions_run_only_on_their_desktop() {
        assert_eq!(ActionType::Gnome("close".to_string()).only_on_desktop(), Some("gnome"));
        assert_eq!(ActionType::ToggleTileWindows.only_on_desktop(), Some("gnome"));
        let kde = ActionType::Kde("kwin".to_string(), "Window Close".to_string());
        assert_eq!(kde.only_on_desktop(), Some("kde"));
        let mac = ActionType::from_string("mac left-half").unwrap();
        assert_eq!(mac, ActionType::Mac("left-half".to_string()));
        assert_eq!(mac.to_string(), "mac left-half");
        assert_eq!(mac.only_on_desktop(), Some("macos"));
        assert_eq!(mac.get_description(), "Left Half");
        assert_eq!(ActionType::Kill.only_on_desktop(), None);
        assert_eq!(ActionType::Execute("true".into()).only_on_desktop(), None);
    }

    #[test]
    fn migration_copies_config_under_the_new_names_and_keeps_the_old_files() {
        let dir = TempDir::new("copy");
        let old = dir.0.join("mygestures/mygestures_gnome.yaml");
        fs::write(&old, "old config").unwrap();
        fs::write(dir.0.join("mygestures/osd_enabled"), "false").unwrap();
        dir.migrate();

        let new = dir.0.join("gestos/gestos_gnome.yaml");
        assert_eq!(fs::read_to_string(new).unwrap(), "old config");
        assert_eq!(fs::read_to_string(dir.0.join("gestos/osd_enabled")).unwrap(), "false");
        assert!(old.exists());
    }

    #[test]
    fn migration_never_overwrites_a_new_config() {
        let dir = TempDir::new("keep");
        fs::write(dir.0.join("mygestures/mygestures.yaml"), "old").unwrap();
        fs::create_dir_all(dir.0.join("gestos")).unwrap();
        fs::write(dir.0.join("gestos/gestos.yaml"), "new").unwrap();
        dir.migrate();
        assert_eq!(fs::read_to_string(dir.0.join("gestos/gestos.yaml")).unwrap(), "new");
    }

    #[test]
    fn migration_rewrites_autostart_and_keeps_custom_arguments() {
        let dir = TempDir::new("autostart");
        let old = dir.0.join("autostart/mygestures.desktop");
        fs::write(
            &old,
            "[Desktop Entry]\nName=MyGestures Daemon\nExec=/usr/local/bin/mygestures -b 8\nIcon=mygestures\n",
        )
        .unwrap();
        dir.migrate();

        let new = fs::read_to_string(dir.0.join("autostart/gestosd.desktop")).unwrap();
        assert!(new.contains("Exec=/usr/local/bin/gestosd -b 8\n"), "{new}");
        assert!(new.contains("Icon=gestos\n"), "{new}");
        assert!(new.contains("Name=Gestos Daemon\n"), "{new}");
        assert!(!new.contains("mygestures"), "{new}");
        assert!(!old.exists());
    }

    #[test]
    fn migration_without_an_old_setup_creates_nothing() {
        let dir = TempDir::new("none");
        dir.migrate();
        assert!(!dir.0.join("gestos").exists());
        assert!(!dir.0.join("autostart/gestosd.desktop").exists());
    }

    #[test]
    fn migration_can_run_twice() {
        let dir = TempDir::new("twice");
        fs::write(dir.0.join("mygestures/mygestures.yaml"), "old").unwrap();
        dir.migrate();
        fs::write(dir.0.join("gestos/gestos.yaml"), "edited").unwrap();
        dir.migrate();
        assert_eq!(fs::read_to_string(dir.0.join("gestos/gestos.yaml")).unwrap(), "edited");
    }

    #[test]
    fn only_sway_and_hyprland_need_a_manual_autostart_line() {
        assert_eq!(manual_autostart_for(Some("sway")).unwrap().2, "exec gestosd");
        assert_eq!(
            manual_autostart_for(Some("hyprland")).unwrap().2,
            "exec-once = gestosd"
        );
        for desktop in [Some("gnome"), Some("kde"), Some("xfce"), None] {
            assert_eq!(manual_autostart_for(desktop), None);
        }
    }

    #[test]
    fn workspace_icons_point_in_their_direction() {
        assert_eq!(ActionType::WorkspaceLeft.get_icon_name(), "go-previous-symbolic");
        assert_eq!(ActionType::WorkspaceRight.get_icon_name(), "go-next-symbolic");
        assert_eq!(ActionType::WorkspaceUp.get_icon_name(), "go-up-symbolic");
        assert_eq!(ActionType::WorkspaceDown.get_icon_name(), "go-down-symbolic");
    }

    #[test]
    fn gnome_actions_have_icons_that_exist() {
        let keys = "activate-window-menu always-on-top begin-move begin-resize close cycle-group \
            cycle-group-backward cycle-panels cycle-panels-backward cycle-windows \
            cycle-windows-backward lower maximize maximize-horizontally maximize-vertically \
            minimize move-to-center move-to-corner-ne move-to-monitor-up move-to-side-e \
            move-to-side-n move-to-side-s move-to-side-w move-to-workspace-1 \
            move-to-workspace-last panel-main-menu panel-run-dialog raise raise-or-lower \
            set-spew-mark show-desktop switch-applications switch-group switch-input-source \
            switch-panels switch-to-workspace-1 switch-to-workspace-last \
            switch-to-workspace-left switch-windows toggle-above toggle-fullscreen \
            toggle-maximized toggle-on-all-workspaces unmaximize battery-status calculator \
            decrease-text-size eject email help hibernate home increase-text-size \
            keyboard-brightness-up logout magnifier magnifier-zoom-in magnifier-zoom-out media \
            mic-mute next on-screen-keyboard pause play playback-forward playback-random \
            playback-repeat playback-rewind power previous reboot rfkill rfkill-bluetooth \
            rotate-video-lock screenreader screensaver search shutdown stop suspend \
            toggle-contrast touchpad-off touchpad-on volume-down volume-mute-quiet volume-up \
            www focus-active-notification open-new-window-application-1 \
            screen-brightness-cycle screenshot screenshot-window shift-overview-up \
            show-screen-recording-ui show-screenshot-ui switch-to-application-1 \
            toggle-application-view toggle-message-tray toggle-overview toggle-quick-settings";
        let adwaita = Path::new("/usr/share/icons/Adwaita/symbolic");
        for key in keys.split_whitespace() {
            let icon = gnome_icon_name(key);
            assert_ne!(icon, "preferences-system-symbolic", "{key} has no icon of its own");
            if adwaita.exists() {
                let exists = fs::read_dir(adwaita)
                    .unwrap()
                    .flatten()
                    .any(|context| context.path().join(format!("{icon}.svg")).exists());
                assert!(exists, "{key} uses {icon}, which Adwaita doesn't have");
            }
        }
    }

    #[test]
    fn gnome_icons_ignore_the_static_variants_and_reach_built_in_actions() {
        assert_eq!(gnome_icon_name("play-static"), gnome_icon_name("play"));
        assert_eq!(ActionType::ShowDesktop.get_icon_name(), "user-desktop-symbolic");
        assert_eq!(ActionType::Gnome("eject".to_string()).get_icon_name(), "media-eject-symbolic");
    }

    #[test]
    fn parse_points_skips_malformed_tokens() {
        let points = parse_points("0,0 bad 1,x 10,20.5");
        assert_eq!(
            points,
            vec![Point2D { x: 0.0, y: 0.0 }, Point2D { x: 10.0, y: 20.5 }]
        );
    }

    #[test]
    fn load_rejects_invalid_yaml() {
        let file = TempConfig::new("invalid", "global: [unclosed\n  nope: : :");
        assert!(Configuration::load_from_file(&file.0).is_none());
    }

    #[test]
    fn the_option_to_hide_the_gesture_list_is_dropped() {
        let hidden = TempConfig::new("hide-gestures", "hide_gestures: true\n");
        let config = Configuration::load_from_file(&hidden.0).unwrap();
        assert!(!config.to_yaml().unwrap().contains("hide_gestures"));
    }

    #[test]
    fn the_users_own_actions_are_kept_and_their_commands_listed() {
        let action = "gestos-action-template: 1\nid: mine\nname: Mine\nsteps:\n  - run: echo \"$1\"\n";
        let file = TempConfig::new("own-actions", "");
        let mut config = Configuration::load_from_file(&file.0).unwrap();
        config.action_templates.insert("mine".into(), action.into());
        let written = config.to_yaml().unwrap();
        let read = TempConfig::new("own-actions-read", &written);
        let config = Configuration::load_from_file(&read.0).unwrap();
        assert_eq!(config.action_templates.get("mine").map(String::as_str), Some(action));
        assert_eq!(config.commands(), ["echo \"$1\""]);
    }

    #[test]
    fn the_apps_where_gestures_are_paused_are_kept() {
        let file = TempConfig::new("gestures-paused", "");
        let mut config = Configuration::load_from_file(&file.0).unwrap();
        assert!(!config.to_yaml().unwrap().contains("gestures_paused"));
        config.gestures_paused = vec!["program:steam-games".into(), "org.blender.Blender".into()];
        let read = TempConfig::new("gestures-paused-read", &config.to_yaml().unwrap());
        let config = Configuration::load_from_file(&read.0).unwrap();
        assert_eq!(config.gestures_paused, ["program:steam-games", "org.blender.Blender"]);
    }

    #[test]
    fn the_devices_turned_on_or_off_are_kept() {
        let file = TempConfig::new("devices", "");
        let mut config = Configuration::load_from_file(&file.0).unwrap();
        assert!(!config.to_yaml().unwrap().contains("devices"));
        config.devices.insert("046d:c52b Logitech: \"M720\"".into(), false);
        let read = TempConfig::new("devices-read", &config.to_yaml().unwrap());
        assert_eq!(Configuration::load_from_file(&read.0).unwrap().devices, config.devices);
    }

    #[test]
    fn actions_made_without_a_gesture_are_kept() {
        let file = TempConfig::new("made-actions", "");
        let mut config = Configuration::load_from_file(&file.0).unwrap();
        assert!(!config.to_yaml().unwrap().contains("own_actions"));
        config.own_actions = vec![
            OwnAction { action: "keypress Super+K".into(), ..Default::default() },
            OwnAction { action: "exec echo a\necho b".into(), name: "Jump".into(), apps: vec!["com.apple.Safari".into()] },
        ];
        let read = TempConfig::new("made-actions-read", &config.to_yaml().unwrap());
        assert_eq!(Configuration::load_from_file(&read.0).unwrap().own_actions, config.own_actions);
        // Importing a configuration shows the commands they'd run.
        assert_eq!(config.commands(), ["echo a\necho b"]);
    }

    #[test]
    fn the_programs_turned_on_and_the_users_own_are_kept() {
        let program = "gestos-app: 1\nid: my-game\nname: My Game\nwindows:\n  classes: [MyGame]\n";
        let file = TempConfig::new("programs", "");
        let mut config = Configuration::load_from_file(&file.0).unwrap();
        assert!(!config.to_yaml().unwrap().contains("programs"));
        config.own_programs.insert("my-game".into(), program.into());
        config.programs_on = vec!["steam-games".into(), "my-game".into()];
        let written = config.to_yaml().unwrap();
        let read = TempConfig::new("programs-read", &written);
        let config = Configuration::load_from_file(&read.0).unwrap();
        assert_eq!(config.own_programs.get("my-game").map(String::as_str), Some(program));
        assert_eq!(config.programs_on, ["steam-games", "my-game"]);
        assert!(config.gestures_paused.is_empty());
        // A program runs nothing, so importing a configuration has no more commands to show.
        assert!(config.commands().is_empty());
    }

    #[test]
    fn load_rejects_a_missing_file() {
        assert!(Configuration::load_from_file("/nonexistent/gestos.yaml").is_none());
    }

    #[test]
    fn a_keyboard_action_survives_saving() {
        let action = ActionType::Keyboard(vec![
            KeyStep::Press("Control+L".to_string()),
            KeyStep::Type("a; \"b\"".into()),
            KeyStep::Wait(150),
        ]);
        assert_eq!(ActionType::from_string(&action.to_string()), Some(action));
    }

    #[test]
    fn a_template_action_is_saved_as_its_id() {
        let action = ActionType::Template("convert-to-pdf".to_string());
        assert_eq!(action.to_string(), "template convert-to-pdf");
        assert_eq!(ActionType::from_string("template convert-to-pdf"), Some(action));
        assert_eq!(ActionType::from_string("template"), None);
    }

    #[test]
    fn a_folder_action_is_saved_as_its_path() {
        let action = ActionType::OpenFolder("/home/me/My Projects".to_string());
        assert_eq!(action.to_string(), "open-folder /home/me/My Projects");
        assert_eq!(ActionType::from_string(&action.to_string()), Some(action.clone()));
        assert_eq!(action.get_description(), "Open My Projects");
        assert_eq!(ActionType::from_string("open-folder"), Some(ActionType::OpenFolder(String::new())));
    }

    #[test]
    fn load_reads_gestures_and_marks_abort_as_deleted() {
        let file = TempConfig::new(
            "gestures",
            "global:\n  \"Back\":\n    move: \"100,50 0,50\"\n    do: keypress Alt+Left\n  \"Gone\":\n    move: \"0,0 1,1\"\n    do: abort\n",
        );
        let config = Configuration::load_from_file(&file.0).unwrap();
        assert_eq!(config.gestures.len(), 2);

        let back = config.gestures.iter().find(|g| g.name == "Back").unwrap();
        assert_eq!(back.points.len(), 2);
        assert_eq!(back.actions, vec![ActionType::Keypress("Alt+Left".to_string())]);
        assert!(!back.is_deleted);

        let gone = config.gestures.iter().find(|g| g.name == "Gone").unwrap();
        assert!(gone.is_deleted);
    }

    #[test]
    fn a_script_of_several_lines_loads_back_as_it_was() {
        let file = TempConfig::new("script", "global:\n  \"Back\":\n    move: \"100,50 0,50\"\n    do: kill\n");
        let mut config = Configuration::load_from_file(&file.0).unwrap();
        let script = "for f in \"$@\"; do\n    echo \"$f\"\ndone\n\techo 'done: ok' # end";
        let action = ActionType::Execute(ShellCommand::new(script, true));
        config.gestures[0].actions = vec![action.clone()];
        config.save_to_file().unwrap();
        let reloaded = Configuration::load_from_file(&file.0).unwrap();
        assert_eq!(reloaded.gestures[0].actions, vec![action]);
    }

    #[test]
    fn saved_config_loads_back_with_the_same_gestures() {
        let file = TempConfig::new(
            "roundtrip",
            "global:\n  \"Back\":\n    move: \"100,50 0,50\"\n    do: keypress Alt+Left\n  \"Close\":\n    move: \"0,0 0,100\"\n    do: kill\n",
        );
        let original = Configuration::load_from_file(&file.0).unwrap();
        original.save_to_file().unwrap();
        let reloaded = Configuration::load_from_file(&file.0).unwrap();

        assert_eq!(reloaded.gestures.len(), original.gestures.len());
        for gesture in &original.gestures {
            let copy = reloaded
                .gestures
                .iter()
                .find(|g| g.name == gesture.name)
                .unwrap();
            assert_eq!(copy.points, gesture.points);
            assert_eq!(copy.actions, gesture.actions);
        }
    }

    fn gesture(name: &str, actions: Vec<ActionType>) -> Gesture {
        Gesture {
            id: format!("id-{}", name.len()),
            name: name.to_string(),
            raw_movement: "0,0 10,10".to_string(),
            points: parse_points("0,0 10,10"),
            actions,
            is_custom: true,
            is_modified: false,
            is_deleted: false,
            modifiers: Modifiers::default(),
            apps: Vec::new(),
        }
    }

    #[test]
    fn a_command_is_only_given_the_variables_when_asked() {
        let plain = ActionType::from_string("exec notify-send hi").unwrap();
        assert_eq!(plain, ActionType::Execute(ShellCommand::new("notify-send hi", false)));
        let given = ActionType::Execute(ShellCommand::new(r#"upload.sh "$@""#, true));
        assert_eq!(given.to_string(), r#"exec-with-variables upload.sh "$@""#);
        assert_eq!(ActionType::from_string(&given.to_string()), Some(given));
    }

    #[test]
    fn the_commands_gestures_run_are_listed_once() {
        use crate::key_steps::KeyStep;
        let mut deleted = gesture("Old", vec![ActionType::Execute("rm -rf ~/old".into())]);
        deleted.is_deleted = true;
        let config = Configuration {
            gestures: vec![
                gesture("Backup", vec![ActionType::Execute("backup.sh".into())]),
                gesture(
                    "Upload",
                    vec![ActionType::Keyboard(vec![
                        KeyStep::Press("Control+C".into()),
                        KeyStep::Run("upload.sh \"$@\"".into()),
                        KeyStep::Run("backup.sh".into()),
                    ])],
                ),
                gesture("Close", vec![ActionType::Kill]),
                deleted,
            ],
            user_config_path: PathBuf::new(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        assert_eq!(config.commands(), ["backup.sh", "upload.sh \"$@\""]);
    }

    #[test]
    fn a_gesture_for_several_apps_becomes_one_for_each() {
        let mut both = gesture("Back", vec![ActionType::Keypress("Alt+Left".into())]);
        both.apps = vec!["org.gnome.Nautilus".into(), "org.gnome.Epiphany".into()];
        let mut one = gesture("Copy", vec![ActionType::Keypress("Control+C".into())]);
        one.apps = vec!["org.gnome.TextEditor".into()];
        let mut config = Configuration {
            gestures: vec![both, one],
            user_config_path: PathBuf::new(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        let name = |app: &str| app.rsplit('.').next().unwrap().to_string();
        assert!(config.split_gestures_for_several_apps(name));
        let named: Vec<(&str, &[String])> =
            config.gestures.iter().map(|g| (g.name.as_str(), g.apps.as_slice())).collect();
        assert_eq!(named[0], ("Back (Nautilus)", &["org.gnome.Nautilus".to_string()][..]));
        assert_eq!(named[1], ("Back (Epiphany)", &["org.gnome.Epiphany".to_string()][..]));
        assert_eq!(named[2].0, "Copy");
        assert_ne!(config.gestures[0].id, config.gestures[1].id);
        assert!(!config.split_gestures_for_several_apps(name));
    }

    fn save_and_reload(test_name: &str, gestures: Vec<Gesture>) -> Configuration {
        let file = TempConfig::new(test_name, "");
        let config = Configuration {
            gestures,
            user_config_path: file.0.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();
        Configuration::load_from_file(&file.0).expect("saved config must be valid YAML")
    }

    #[test]
    fn only_the_first_action_of_a_list_is_used() {
        let file = TempConfig::new(
            "list",
            "global:
  \"Both\":
    move: \"0,0 9,9\"
    do:
      - kill
      - raise
",
        );
        let config = Configuration::load_from_file(&file.0).unwrap();
        assert_eq!(config.gestures[0].actions, vec![ActionType::Kill]);

        config.save_to_file().unwrap();
        let saved = fs::read_to_string(&file.0).unwrap();
        assert!(saved.contains("do: kill"), "{saved}");
        assert!(!saved.contains("raise"), "{saved}");
    }

    #[test]
    fn the_apps_a_gesture_works_in_survive_saving() {
        let mut limited = gesture("Close Tab", vec![ActionType::Keypress("Control+W".into())]);
        limited.apps = vec!["org.mozilla.firefox".to_string()];
        let reloaded = save_and_reload("apps", vec![limited, gesture("Back", Vec::new())]);
        let apps = |name: &str| {
            reloaded.gestures.iter().find(|g| g.name == name).unwrap().apps.clone()
        };
        assert_eq!(apps("Close Tab"), ["org.mozilla.firefox"]);
        assert!(apps("Back").is_empty());
    }

    #[test]
    fn a_gesture_limited_to_apps_only_works_in_them() {
        let mut limited = gesture("Close Tab", Vec::new());
        limited.apps = vec!["org.mozilla.firefox".to_string()];
        assert!(limited.works_in(Some("org.mozilla.firefox")));
        assert!(!limited.works_in(Some("org.gnome.TextEditor")));
        assert!(!limited.works_in(None));
        let everywhere = gesture("Back", Vec::new());
        assert!(everywhere.works_in(Some("org.gnome.TextEditor")));
        assert!(everywhere.works_in(None));
    }

    #[test]
    fn saving_keeps_a_gesture_with_no_actions() {
        let reloaded = save_and_reload("none", vec![gesture("Empty", Vec::new())]);
        assert_eq!(reloaded.gestures.len(), 1);
        assert!(reloaded.gestures[0].actions.is_empty());
    }

    #[test]
    fn saving_preserves_yaml_special_characters() {
        let name = "Say \"hi\": it's #1";
        let command = r#"echo "a: b" # not a comment \ 'quoted' [x] {y}"#;
        let actions = vec![ActionType::Execute(command.into())];
        let reloaded = save_and_reload("special", vec![gesture(name, actions.clone())]);
        assert_eq!(reloaded.gestures[0].name, name);
        assert_eq!(reloaded.gestures[0].actions, actions);
    }

    #[test]
    fn saving_preserves_ids_and_order() {
        let gestures = vec![
            gesture("Zebra", vec![ActionType::Kill]),
            gesture("A", vec![ActionType::Raise]),
        ];
        let reloaded = save_and_reload("ids", gestures.clone());
        let ids: Vec<_> = reloaded.gestures.iter().map(|g| g.id.clone()).collect();
        assert_eq!(ids, vec![gestures[0].id.clone(), gestures[1].id.clone()]);
        assert_eq!(reloaded.gestures[0].name, "Zebra");
    }

    #[test]
    fn saving_an_empty_config_stays_loadable() {
        assert!(save_and_reload("empty", Vec::new()).gestures.is_empty());
    }

    #[test]
    fn saving_keeps_permissions_and_leaves_no_temp_file() {
        use std::os::unix::fs::PermissionsExt;
        let file = TempConfig::new("perms", "");
        fs::set_permissions(&file.0, fs::Permissions::from_mode(0o600)).unwrap();
        let config = Configuration {
            gestures: vec![gesture("One", vec![ActionType::Kill])],
            user_config_path: file.0.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();

        let mode = fs::metadata(&file.0).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let mut temp_name = file.0.clone().into_os_string();
        temp_name.push(format!(".{}.tmp", std::process::id()));
        assert!(!Path::new(&temp_name).exists());
    }

    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_config_others_can_write_to_is_refused() {
        let file = TempConfig::new("trust", "global:\n");
        set_mode(&file.0, 0o644);
        assert!(Configuration::load_trusted(&file.0).is_ok());
        for mode in [0o664, 0o646, 0o666] {
            set_mode(&file.0, mode);
            let problem = Configuration::load_trusted(&file.0).unwrap_err();
            assert!(problem.contains("chmod go-w"), "{problem}");
        }
    }

    #[test]
    fn a_config_of_another_user_or_in_an_open_folder_is_refused() {
        let file = TempConfig::new("trust-owner", "global:\n");
        set_mode(&file.0, 0o644);
        let metadata = fs::metadata(&file.0).unwrap();
        let mine = unsafe { libc::getuid() };
        assert!(config_permission_problem(&file.0, &metadata, &[], mine).is_none());
        if mine != 0 {
            let problem = config_permission_problem(&file.0, &metadata, &[], mine + 1);
            assert!(problem.unwrap().contains("another user"));
        }

        let dir = TempDir::new("trust-folder");
        set_mode(&dir.0, 0o777);
        let open = fs::metadata(&dir.0).unwrap();
        assert!(config_permission_problem(&file.0, &metadata, &[open], mine).is_some());
        set_mode(&dir.0, 0o1777);
        let sticky = fs::metadata(&dir.0).unwrap();
        assert!(config_permission_problem(&file.0, &metadata, &[sticky], mine).is_none());
        if mine != 0 {
            set_mode(&dir.0, 0o755);
            let owned = fs::metadata(&dir.0).unwrap();
            let problem = config_permission_problem(&file.0, &metadata, &[owned], mine + 1);
            assert!(problem.unwrap().contains("another user"));
        }
    }

    #[test]
    fn an_open_folder_anywhere_on_the_way_is_refused() {
        let dir = TempDir::new("trust-chain");
        let inner = dir.0.join("private");
        fs::create_dir_all(&inner).unwrap();
        let config = inner.join("gestos.yaml");
        fs::write(&config, "global:\n").unwrap();
        set_mode(&config, 0o644);
        set_mode(&inner, 0o755);
        set_mode(&dir.0, 0o755);
        assert!(Configuration::load_trusted(&config).is_ok());
        set_mode(&dir.0, 0o777);
        let problem = Configuration::load_trusted(&config).unwrap_err();
        assert!(problem.contains("any user"), "{problem}");
    }

    #[test]
    fn a_symlink_in_an_open_folder_is_refused() {
        let dir = TempDir::new("trust-link");
        let real = dir.0.join("real");
        let open = dir.0.join("open");
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(&open).unwrap();
        let config = real.join("gestos.yaml");
        fs::write(&config, "global:\n").unwrap();
        set_mode(&config, 0o644);
        set_mode(&real, 0o755);
        set_mode(&open, 0o777);
        set_mode(&dir.0, 0o755);
        let link = open.join("gestos.yaml");
        std::os::unix::fs::symlink(&config, &link).unwrap();
        assert!(Configuration::load_trusted(&config).is_ok());
        assert!(Configuration::load_trusted(&link).is_err());
    }

    #[test]
    fn an_imported_config_loses_write_access_for_others() {
        let file = TempConfig::new("import", "global:\n");
        set_mode(&file.0, 0o666);
        assert!(Configuration::load_trusted(&file.0).is_err());
        remove_write_access_for_others(&file.0).unwrap();
        assert!(Configuration::load_trusted(&file.0).is_ok());
    }

    #[test]
    fn saving_takes_away_write_access_for_others() {
        use std::os::unix::fs::PermissionsExt;
        let file = TempConfig::new("strip", "");
        set_mode(&file.0, 0o664);
        let config = Configuration {
            gestures: Vec::new(),
            user_config_path: file.0.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();
        assert_eq!(fs::metadata(&file.0).unwrap().permissions().mode() & 0o777, 0o644);
        assert!(Configuration::load_trusted(&file.0).is_ok());
    }

    #[test]
    fn a_new_config_is_only_readable_by_its_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("private");
        let path = dir.0.join("gestos.yaml");
        let config = Configuration {
            gestures: Vec::new(),
            user_config_path: path.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(Configuration::load_trusted(&path).is_ok());
    }

    #[test]
    fn the_key_slider_is_kept_and_only_written_when_on() {
        let file = TempConfig::new("key-slider", "key_slider: brightness\nkey_slider_key: menu\n");
        let mut config = Configuration::load_from_file(&file.0).unwrap();
        assert_eq!(config.key_slider, Some(crate::slider::SliderTarget::Brightness));
        assert_eq!(config.key_slider_keys(), Some(vec!["menu"]));
        config.save_to_file().unwrap();
        let reloaded = Configuration::load_from_file(&file.0).unwrap();
        assert_eq!(reloaded.key_slider, Some(crate::slider::SliderTarget::Brightness));
        assert_eq!(reloaded.key_slider_key.as_deref(), Some("menu"));
        config.key_slider = None;
        config.key_slider_key = None;
        assert_eq!(config.key_slider_keys(), None);
        config.save_to_file().unwrap();
        assert!(!fs::read_to_string(&file.0).unwrap().contains("key_slider"));
    }

    #[test]
    fn the_key_slider_falls_back_to_the_usual_key() {
        let file = TempConfig::new("key-slider-usual", "key_slider: volume\nkey_slider_key: nonsense\n");
        let config = Configuration::load_from_file(&file.0).unwrap();
        let usual = if cfg!(target_os = "macos") { "fn" } else { "capslock" };
        assert_eq!(config.key_slider_keys(), Some(vec![usual]));
    }

    #[test]
    fn the_wheel_slider_survives_being_written_and_read_back() {
        use crate::slider::SliderTarget;
        for target in SliderTarget::ALL {
            let action = ActionType::WheelSlider(target);
            assert_eq!(ActionType::from_string(&action.to_string()), Some(action.clone()));
            assert!(!action.acts_on_active_app());
        }
        assert_eq!(ActionType::from_string("wheel-slider bass"), None);
        assert_eq!(ActionType::WheelSlider(SliderTarget::Volume).get_description(), "Wheel Adjusts Volume");
    }

    #[test]
    fn the_overview_click_is_kept_and_only_written_when_on() {
        let file = TempConfig::new("overview-click", "");
        let mut config = Configuration {
            gestures: Vec::new(),
            user_config_path: file.0.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();
        assert!(!fs::read_to_string(&file.0).unwrap().contains("overview_click"));
        config.overview_click = true;
        config.save_to_file().unwrap();
        assert!(Configuration::load_from_file(&file.0).unwrap().overview_click);
    }

    #[test]
    fn toggling_the_middle_button_is_read_as_it_is_written() {
        for action in [ActionType::ToggleMiddleButtonWindows, ActionType::ToggleMiddleClickPaste] {
            assert_eq!(ActionType::from_string(&action.to_string()), Some(action));
        }
    }

    #[test]
    fn controlling_windows_with_the_middle_button_is_kept_and_only_written_when_on() {
        let file = TempConfig::new("middle-button-windows", "");
        let mut config = Configuration {
            gestures: Vec::new(),
            user_config_path: file.0.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();
        assert!(!fs::read_to_string(&file.0).unwrap().contains("middle_button_windows"));
        config.middle_button_windows = true;
        config.save_to_file().unwrap();
        assert!(Configuration::load_from_file(&file.0).unwrap().middle_button_windows);
    }

    #[test]
    fn saving_through_a_symlink_keeps_the_symlink() {
        let target = TempConfig::new("link-target", "");
        let link = std::env::temp_dir().join(format!("gestos-link-{}", std::process::id()));
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&target.0, &link).unwrap();
        let config = Configuration {
            gestures: vec![gesture("One", vec![ActionType::Kill])],
            user_config_path: link.clone(),
            button: None,
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();

        let is_link = fs::symlink_metadata(&link).unwrap().file_type().is_symlink();
        let saved = fs::read_to_string(&target.0).unwrap();
        fs::remove_file(&link).unwrap();
        assert!(is_link);
        assert!(saved.contains("One"));
    }

    #[test]
    fn saving_keeps_a_gestures_modifiers() {
        let mut with_modifiers = gesture("Held", vec![ActionType::Kill]);
        with_modifiers.modifiers = Modifiers::parse("ctrl+super");
        let reloaded = save_and_reload(
            "modifiers",
            vec![with_modifiers.clone(), gesture("Plain", vec![ActionType::Raise])],
        );
        assert_eq!(reloaded.gestures[0].modifiers, with_modifiers.modifiers);
        assert!(reloaded.gestures[1].modifiers.is_empty());
        assert!(reloaded.uses_modifiers());
    }

    #[test]
    fn desktop_actions_do_not_show_their_internal_keys() {
        let gnome = gesture("Move window", vec![ActionType::Gnome("move-to-side-n".to_string())]);
        assert_eq!(gnome.action_description(), "");
        let kde = gesture("Overview", vec![ActionType::Kde("kwin".into(), "Overview".into())]);
        assert_eq!(kde.action_description(), "");
        let keys = gesture("Back", vec![ActionType::Keypress("Alt+Left".to_string())]);
        assert_eq!(keys.action_description(), "Press keys: Alt+Left");
    }

    #[test]
    fn a_command_is_shown_by_its_files_names() {
        assert_eq!(short_command("/home/me/bin/backup.sh --now"), "backup.sh --now");
        assert_eq!(short_command("~/scripts/sync.sh"), "sync.sh");
        assert_eq!(short_command("bash ./tools/run.sh"), "bash run.sh");
        assert_eq!(short_command("'/home/me/My Scripts/clean up.sh' -v"), "\"clean up.sh\" -v");
        assert_eq!(short_command("xdg-open https://example.org/page"), "xdg-open https://example.org/page");
        assert_eq!(short_command("gedit"), "gedit");
        assert_eq!(short_command("/"), "/");
        assert_eq!(
            ActionType::Execute("/usr/local/bin/notes.sh".into()).get_description(),
            "Run: notes.sh"
        );
    }

    #[test]
    fn a_config_without_modifiers_does_not_use_them() {
        let plain = save_and_reload("plain", vec![gesture("Plain", vec![ActionType::Raise])]);
        assert!(!plain.uses_modifiers());
    }

    #[test]
    fn the_button_to_draw_with_is_kept() {
        let file = TempConfig::new("button", "");
        let config = Configuration {
            gestures: vec![gesture("One", vec![ActionType::Kill])],
            user_config_path: file.0.clone(),
            button: Some(2),
            overview_click: false,
            middle_button_windows: false,
            act_on_window_under_pointer: false,
            show_path: true,
            disabled_templates: Vec::new(),
            action_templates: Default::default(),
            programs_on: Vec::new(),
            own_actions: Vec::new(),
            own_programs: Default::default(),
            gestures_paused: Vec::new(),
            devices: Default::default(),
            key_slider: None,
            key_slider_key: None,
            action_wheels: Default::default(),
        };
        config.save_to_file().unwrap();
        assert_eq!(Configuration::load_from_file(&file.0).unwrap().button, Some(2));
    }

    #[test]
    fn a_config_that_reduced_notifications_still_loads() {
        let file = TempConfig::new(
            "old-notifications",
            "global:\n  \"Back\":\n    move: \"100,50 0,50\"\n    do: keypress Alt+Left\n\
             reduce_notifications: true\n",
        );
        let config = Configuration::load_from_file(&file.0).unwrap();
        assert_eq!(config.gestures.len(), 1);

        config.save_to_file().unwrap();
        let saved = fs::read_to_string(&file.0).unwrap();
        assert!(!saved.contains("reduce_notifications"), "{saved}");
    }

    #[test]
    fn a_new_gestures_file_has_no_gestures() {
        let file = TempConfig::new("new-file", &empty_config_text());
        let config = Configuration::load_from_file(&file.0).unwrap();
        assert!(config.gestures.is_empty());
    }

    #[test]
    fn the_shipped_config_is_valid_and_has_no_gestures() {
        let file = TempConfig::new("shipped", include_str!("../gestos.yaml"));
        let config = Configuration::load_from_file(&file.0).unwrap();
        assert!(config.gestures.is_empty());
    }
}
