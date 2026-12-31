//! The shape of the screen, for pointers that say where they are on it in units of their own.

use std::path::Path;

/// How many times wider than it's high the screen is, if that can be told.
pub fn width_to_height() -> Option<f64> {
    let (width, height) = if crate::active_app::is_x11_session() { x11_size() } else { size_in(Path::new("/sys/class/drm")) }?;
    (width > 0 && height > 0).then(|| f64::from(width) / f64::from(height))
}

/// The size of the whole X11 screen, every monitor in it included, as a pointer covers it.
fn x11_size() -> Option<(u32, u32)> {
    use x11rb::connection::Connection;
    let (conn, screen) = x11rb::connect(None).ok()?;
    let screen = conn.setup().roots.get(screen)?;
    Some((screen.width_in_pixels.into(), screen.height_in_pixels.into()))
}

/// The size of the only monitor in use, from a tree like /sys/class/drm: Wayland has no one way
/// to ask. The first of its modes is the one it prefers, which in a virtual machine is the size
/// of its window. With more monitors, how they're arranged isn't known.
fn size_in(sys_drm: &Path) -> Option<(u32, u32)> {
    let mut sizes = std::fs::read_dir(sys_drm).ok()?.flatten().filter_map(|entry| {
        let enabled = std::fs::read_to_string(entry.path().join("enabled")).ok()?;
        if enabled.trim() != "enabled" {
            return None;
        }
        let modes = std::fs::read_to_string(entry.path().join("modes")).ok()?;
        let (width, height) = modes.lines().next()?.split_once('x')?;
        Some((width.parse().ok()?, height.trim_end_matches('i').parse().ok()?))
    });
    let size = sizes.next()?;
    sizes.next().is_none().then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_size_is_the_only_monitors_preferred_one() {
        let root = std::env::temp_dir().join(format!("gestos-drm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let add = |name: &str, enabled: &str, modes: &str| {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("enabled"), format!("{enabled}\n")).unwrap();
            fs::write(root.join(name).join("modes"), modes).unwrap();
        };
        fs::create_dir_all(root.join("card0")).unwrap();
        add("card0-HDMI-A-1", "disabled", "");
        assert_eq!(size_in(&root), None);
        add("card0-Virtual-1", "enabled", "1196x800\n5120x2160\n");
        assert_eq!(size_in(&root), Some((1196, 800)));
        add("card0-Virtual-2", "enabled", "1920x1080\n");
        assert_eq!(size_in(&root), None);
        let _ = fs::remove_dir_all(&root);
    }
}
