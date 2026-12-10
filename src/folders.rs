//! The folders gestures can open: on Linux, the bookmarks of Files and other GTK file managers,
//! and on macOS, the standard folders of Finder's sidebar. Each is offered as "Open <name>".

use std::path::{Path, PathBuf};

/// A folder to open: a path, or the address of one that isn't on this computer, like
/// `sftp://server/home`, as the file manager reaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    pub location: String,
}

/// Where Files and other GTK file managers keep their bookmarks, which GTK 4 still reads there.
pub fn bookmarks_file() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(config.join("gtk-3.0").join("bookmarks"))
}

/// The bookmarked folders, read again each time so that changes are followed: none when there's
/// no bookmarks file.
pub fn bookmarked_folders() -> Vec<Folder> {
    let home = std::env::var("HOME").unwrap_or_default();
    bookmarks_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|text| parse_bookmarks(&text, &home))
        .unwrap_or_default()
}

/// Reads a bookmarks file: a line for each, its address and then, after a space, the name it's
/// given, if any. Folders on this computer are kept as paths. The home folder is left out, as it
/// has an action of its own, and so is any bookmark listed twice.
pub fn parse_bookmarks(text: &str, home: &str) -> Vec<Folder> {
    let mut folders: Vec<Folder> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let (address, label) = match line.split_once(' ') {
            Some((address, label)) => (address, label.trim()),
            None => (line, ""),
        };
        if address.is_empty() || !address.contains("://") {
            continue;
        }
        let location = match address.strip_prefix("file://") {
            // A file address names its host before the path, which is empty for this computer.
            Some(rest) => match rest.find('/') {
                Some(start) if rest[..start].is_empty() || rest[..start] == *"localhost" => {
                    match decode_percents(&rest[start..]) {
                        Some(path) => trimmed_path(&path),
                        None => continue,
                    }
                }
                _ => continue,
            },
            None => address.to_string(),
        };
        if !home.is_empty() && location == trimmed_path(home) {
            continue;
        }
        if folders.iter().any(|folder| folder.location == location) {
            continue;
        }
        let name = if label.is_empty() { folder_name(&location) } else { label.to_string() };
        folders.push(Folder { name, location });
    }
    with_distinct_names(folders)
}

/// The standard folders of Finder's sidebar that are on this Mac, by the name Finder shows. The
/// home folder isn't one, as it has an action of its own.
pub fn mac_standard_folders(home: &str) -> Vec<Folder> {
    let home = Path::new(home);
    let folders = [
        ("Applications", PathBuf::from("/Applications")),
        ("Desktop", home.join("Desktop")),
        ("Documents", home.join("Documents")),
        ("Downloads", home.join("Downloads")),
        ("iCloud Drive", home.join("Library/Mobile Documents/com~apple~CloudDocs")),
    ];
    folders
        .into_iter()
        .filter(|(_, path)| path.is_dir())
        .map(|(name, path)| Folder { name: name.to_string(), location: path.to_string_lossy().into_owned() })
        .collect()
}

/// A folder's name, from where it is: the last part of its path or address, as a file manager
/// shows a folder with no name of its own. The top of a server is named by the server.
pub fn folder_name(location: &str) -> String {
    let trimmed = location.trim_end_matches('/');
    let after_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    let last = after_scheme.rsplit('/').next().unwrap_or(after_scheme);
    let name = if location.contains("://") { decode_percents(last).unwrap_or_else(|| last.to_string()) } else { last.to_string() };
    if name.is_empty() {
        location.to_string()
    } else {
        name
    }
}

/// Folders of the same name are told apart by the folder each is in, as "Open src (gestos)".
fn with_distinct_names(folders: Vec<Folder>) -> Vec<Folder> {
    let names: Vec<String> = folders.iter().map(|folder| folder.name.clone()).collect();
    folders
        .into_iter()
        .map(|folder| {
            if names.iter().filter(|name| **name == folder.name).count() < 2 {
                return folder;
            }
            let parent = folder.location.trim_end_matches('/').rsplit_once('/').map(|(parent, _)| folder_name(parent));
            match parent {
                Some(parent) if !parent.is_empty() => Folder { name: format!("{} ({parent})", folder.name), ..folder },
                _ => folder,
            }
        })
        .collect()
}

fn trimmed_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

/// An address's `%20` and the like, as the characters they stand for. None when they don't make
/// text.
fn decode_percents(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, location: &str) -> Folder {
        Folder { name: name.to_string(), location: location.to_string() }
    }

    #[test]
    fn reads_bookmarks_as_paths_with_their_names() {
        let text = "file:///home/me/Documents\nfile:///home/me/My%20Projects Work\n\n";
        assert_eq!(
            parse_bookmarks(text, "/home/me"),
            [folder("Documents", "/home/me/Documents"), folder("Work", "/home/me/My Projects")]
        );
    }

    #[test]
    fn keeps_other_computers_folders_as_addresses() {
        let text = "sftp://server.local/srv/www\nsmb://nas/Shared%20Files Shared\n";
        assert_eq!(
            parse_bookmarks(text, "/home/me"),
            [folder("www", "sftp://server.local/srv/www"), folder("Shared", "smb://nas/Shared%20Files")]
        );
    }

    #[test]
    fn leaves_out_home_repeats_and_what_isnt_a_bookmark() {
        let text = "file:///home/me/\n/home/me/Music\nfile:///home/me/Music\nfile:///home/me/Music/\n";
        assert_eq!(parse_bookmarks(text, "/home/me"), [folder("Music", "/home/me/Music")]);
    }

    #[test]
    fn leaves_out_files_on_other_hosts_and_broken_addresses() {
        let text = "file://other/home/me/Music\nfile:///home/me/%FF\nfile:///home/me/Videos\n";
        assert_eq!(parse_bookmarks(text, "/home/me"), [folder("Videos", "/home/me/Videos")]);
    }

    #[test]
    fn tells_folders_of_the_same_name_apart() {
        let text = "file:///home/me/gestos/src\nfile:///home/me/other/src\nfile:///home/me/Music\n";
        assert_eq!(
            parse_bookmarks(text, "/home/me"),
            [
                folder("src (gestos)", "/home/me/gestos/src"),
                folder("src (other)", "/home/me/other/src"),
                folder("Music", "/home/me/Music"),
            ]
        );
    }

    #[test]
    fn names_a_server_by_itself() {
        assert_eq!(folder_name("sftp://server.local/"), "server.local");
        assert_eq!(folder_name("/"), "/");
        assert_eq!(folder_name("/home/me/Downloads"), "Downloads");
    }

    #[test]
    fn offers_the_macs_standard_folders_that_are_there() {
        let home = std::env::temp_dir().join(format!("gestos-folders-{}", std::process::id()));
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        std::fs::create_dir_all(home.join("Desktop")).unwrap();
        let found = mac_standard_folders(&home.to_string_lossy());
        let names: Vec<&str> = found.iter().map(|folder| folder.name.as_str()).collect();
        assert!(names.contains(&"Desktop") && names.contains(&"Downloads"));
        assert!(!names.contains(&"Documents") && !names.contains(&"iCloud Drive"));
        let _ = std::fs::remove_dir_all(home);
    }
}
