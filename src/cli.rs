//! The words `gestos` takes on the command line, to control gestures from a terminal or a script
//! without opening the window.

/// What `gestos` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Turns gestures on, and on at login, as the switch in the app does.
    Start,
    /// Turns gestures off, and off at login.
    Stop,
    /// Says whether gestures are on.
    Status,
    /// Reads the gestures and settings again.
    Reload,
    /// Opens the window, as `gestos` alone does.
    Open,
    /// Closes the window, if it's open. Gestures keep working.
    Quit,
    Help,
    Version,
}

/// The exit status of `gestos status` when gestures are off, as `systemctl status` uses.
pub const EXIT_NOT_RUNNING: i32 = 3;

/// The exit status for words `gestos` doesn't know.
pub const EXIT_USAGE: i32 = 2;

pub const HELP: &str = "\
Usage: gestos [COMMAND]

Without a command, opens the Gestos window.

Commands:
  start     Turn gestures on. They also start at login.
  stop      Turn gestures off. They also stay off at login.
  status    Say whether gestures are on. Exits with 0 when they are, 3 when not.
  reload    Read your gestures and settings again.
  open      Open the Gestos window.
  quit      Close the Gestos window. Gestures keep working.
  help      Show this help.
  version   Show the version.

\"enable\" and \"disable\" are the same as \"start\" and \"stop\".
";

/// Reads the arguments after the program's name. `None` leaves them to the options that start
/// with a dash, like `--debug-info`, or opens the window when there are none. An unknown word,
/// or a word after the command, is returned as the error.
pub fn parse(args: &[String]) -> Result<Option<Command>, String> {
    let Some(first) = args.first() else { return Ok(None) };
    let command = match first.as_str() {
        "start" | "enable" => Command::Start,
        "stop" | "disable" => Command::Stop,
        "status" => Command::Status,
        "reload" => Command::Reload,
        "open" => Command::Open,
        "quit" => Command::Quit,
        "help" | "--help" | "-h" => Command::Help,
        "version" | "--version" | "-V" => Command::Version,
        word if word.starts_with('-') => return Ok(None),
        word => return Err(word.to_string()),
    };
    match args.get(1) {
        Some(extra) => Err(extra.clone()),
        None => Ok(Some(command)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Option<Command>, String> {
        parse(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn each_command_is_known_by_its_word() {
        assert_eq!(parsed(&["start"]), Ok(Some(Command::Start)));
        assert_eq!(parsed(&["enable"]), Ok(Some(Command::Start)));
        assert_eq!(parsed(&["stop"]), Ok(Some(Command::Stop)));
        assert_eq!(parsed(&["disable"]), Ok(Some(Command::Stop)));
        assert_eq!(parsed(&["status"]), Ok(Some(Command::Status)));
        assert_eq!(parsed(&["reload"]), Ok(Some(Command::Reload)));
        assert_eq!(parsed(&["open"]), Ok(Some(Command::Open)));
        assert_eq!(parsed(&["quit"]), Ok(Some(Command::Quit)));
        assert_eq!(parsed(&["--help"]), Ok(Some(Command::Help)));
        assert_eq!(parsed(&["-h"]), Ok(Some(Command::Help)));
        assert_eq!(parsed(&["--version"]), Ok(Some(Command::Version)));
    }

    #[test]
    fn options_with_a_dash_and_no_arguments_are_left_as_they_were() {
        assert_eq!(parsed(&[]), Ok(None));
        assert_eq!(parsed(&["--start"]), Ok(None));
        assert_eq!(parsed(&["--debug-info"]), Ok(None));
        assert_eq!(parsed(&["--overlay"]), Ok(None));
    }

    #[test]
    fn unknown_words_and_extra_words_are_refused() {
        assert_eq!(parsed(&["restart"]), Err("restart".to_string()));
        assert_eq!(parsed(&["start", "now"]), Err("now".to_string()));
    }

    #[test]
    fn the_help_names_every_command() {
        for word in ["start", "stop", "status", "reload", "open", "quit", "help", "version"] {
            assert!(HELP.contains(&format!("\n  {word} ")), "{word}");
        }
    }
}
