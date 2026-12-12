//! The Accessibility permission from one build of Gestos to the next. macOS keeps the permission
//! with the signature Gestos had when it was given, its "designated requirement". A build signed
//! another way, as every ad hoc build is, doesn't match it: Gestos still shows as on in Privacy &
//! Security, but macOS says no, and turning it off and on there keeps the old signature. Only
//! taking Gestos out of the list, by hand or with `tccutil reset`, lets the new build be given it.
//!
//! So the signature of the build that was last given the permission is kept, and a build that
//! isn't given it, and is signed another way, knows that's why.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub const BUNDLE_ID: &str = "io.github.deters.Gestos";

/// The Gestos.app this runs from: Contents/MacOS/gestos in it. None when run on its own, as tests
/// are.
fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?.to_path_buf();
    (app.extension()? == "app").then_some(app)
}

/// What macOS checks a build against to give it a permission: an ad hoc build's own hash, or the
/// certificate it was signed with. Read once, from codesign.
pub fn signature() -> Option<&'static str> {
    static SIGNATURE: OnceLock<Option<String>> = OnceLock::new();
    SIGNATURE.get_or_init(read_signature).as_deref()
}

fn read_signature() -> Option<String> {
    let app = app_bundle()?;
    let output = Command::new("/usr/bin/codesign").arg("-d").arg("-r-").arg(&app).output().ok()?;
    // codesign writes what it read to standard error and the requirement to standard output,
    // which some versions mix up.
    designated(&String::from_utf8_lossy(&output.stdout)).or_else(|| designated(&String::from_utf8_lossy(&output.stderr)))
}

/// The designated requirement in what `codesign -d -r-` writes.
fn designated(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("designated => "))
        .map(|requirement| requirement.trim().to_string())
        .filter(|requirement| !requirement.is_empty())
}

/// How this build is signed, for the debugging report.
pub fn signed_how() -> &'static str {
    match signature() {
        None => "unknown",
        Some(requirement) if requirement.starts_with("cdhash") => "ad hoc",
        Some(_) => "with a certificate",
    }
}

/// Where the signature of the build last given the permission is kept.
fn given_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join("Library").join("Application Support").join("Gestos").join("accessibility-signature")
}

fn given_to(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|text| text.trim().to_string()).filter(|text| !text.is_empty())
}

/// Keeps this build's signature as the one given the permission. Off the main thread, as
/// codesign takes a moment the first time.
pub fn remember_given() {
    std::thread::spawn(|| {
        let Some(signature) = signature() else { return };
        let path = given_path();
        if given_to(&path).as_deref() == Some(signature) {
            return;
        }
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Err(e) = std::fs::write(&path, format!("{signature}\n")) {
            eprintln!("gestos: Couldn't write {}: {e}", path.display());
        }
    });
}

/// Whether the permission was last given to a build signed another way than this one, which
/// macOS then still keeps it for.
pub fn given_to_another_build() -> bool {
    match (given_to(&given_path()), signature()) {
        (Some(given), Some(now)) => is_another(&given, now),
        _ => false,
    }
}

fn is_another(given: &str, now: &str) -> bool {
    given != now
}

/// Takes Gestos out of the Accessibility list, with the permission macOS kept for another build,
/// so this one can be given it.
pub fn reset() -> Result<(), String> {
    let output = Command::new("/usr/bin/tccutil")
        .args(["reset", "Accessibility", BUNDLE_ID])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if said.is_empty() { format!("tccutil ended with {}", output.status) } else { said });
    }
    // The permission isn't kept for any build now.
    let _ = std::fs::remove_file(given_path());
    Ok(())
}

/// This build's version, from its Info.plist, as the crate's isn't the one released.
pub fn version() -> Option<String> {
    let plist = std::fs::read_to_string(app_bundle()?.join("Contents").join("Info.plist")).ok()?;
    plist_string(&plist, "CFBundleShortVersionString")
}

/// A string's value in an Info.plist, as compile-app.sh writes them.
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let after = &plist[plist.find(&format!("<key>{key}</key>"))?..];
    let start = after.find("<string>")? + "<string>".len();
    let end = after[start..].find("</string>")?;
    Some(after[start..start + end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_designated_requirement() {
        let ad_hoc = "Executable=/Applications/Gestos.app/Contents/MacOS/gestos\ndesignated => cdhash H\"0123abcd\"\n";
        assert_eq!(designated(ad_hoc).as_deref(), Some("cdhash H\"0123abcd\""));
        let certificate = "designated => identifier \"io.github.deters.Gestos\" and certificate root = H\"89ab\"\n";
        assert_eq!(designated(certificate).as_deref(), Some("identifier \"io.github.deters.Gestos\" and certificate root = H\"89ab\""));
        assert_eq!(designated("Executable=/tmp/gestos\n"), None);
    }

    #[test]
    fn an_ad_hoc_build_is_another_build_after_an_update() {
        assert!(is_another("cdhash H\"0123\"", "cdhash H\"4567\""));
        assert!(!is_another("cdhash H\"0123\"", "cdhash H\"0123\""));
    }

    #[test]
    fn reads_a_string_from_the_info_plist() {
        let plist = "<key>CFBundleName</key>\n\t<string>Gestos</string>\n\t<key>CFBundleShortVersionString</key>\n\t<string>10.1.0</string>";
        assert_eq!(plist_string(plist, "CFBundleShortVersionString").as_deref(), Some("10.1.0"));
        assert_eq!(plist_string(plist, "CFBundleVersion"), None);
    }
}
