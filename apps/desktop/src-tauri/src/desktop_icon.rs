//! Register the AppImage or development window with the current Linux desktop.

use anyhow::{Context, Result, ensure};
use std::{env, fs, io::Write, path::Path};

const ICON: &[u8] = include_bytes!("../icons/icon.png");
const LAUNCHER: &str = include_str!("../packaging/dev.somasim.studio.desktop");
const APPIMAGE_ENTRY: &str = "X-SomaSim-AppImage=true";
const DEV_ENTRY: &str = "X-SomaSim-Dev=true";

/// Let Wayland resolve the GTK application ID through a matching desktop entry.
pub(super) fn register(app_id: &str) -> Result<()> {
    let filename = format!("{app_id}.desktop");
    let data = gtk::glib::user_data_dir();
    let launcher = data.join("applications").join(&filename);
    let installed = || {
        gtk::glib::system_data_dirs()
            .iter()
            .any(|dir| dir.join("applications").join(&filename).is_file())
    };
    let (path, entry_suffix) = if let Some(path) = env::var_os("APPIMAGE") {
        (path.into(), format!("{APPIMAGE_ENTRY}\n"))
    } else if tauri::is_dev() && !installed() {
        // Keep the entry between runs so the desktop can index it before the next window maps.
        (env::current_exe()?, format!("{DEV_ENTRY}\n"))
    } else {
        return remove_dev_entry(&launcher);
    };
    if launcher.exists() {
        let existing = fs::read_to_string(&launcher)?;
        let can_replace = existing.lines().any(|line| line == DEV_ENTRY)
            || (entry_suffix.starts_with(APPIMAGE_ENTRY)
                && existing.lines().any(|line| line == APPIMAGE_ENTRY));
        if !can_replace {
            return Ok(());
        }
    }
    ensure!(
        path.is_absolute() && path.is_file(),
        "invalid Studio executable path"
    );
    let executable = path
        .to_str()
        .context("Studio executable path is not UTF-8")?;
    ensure!(
        !executable.chars().any(char::is_control),
        "Studio executable path contains control characters"
    );

    // Desktop entry values are unescaped before Exec quoting is parsed.
    let executable = executable
        .replace('\\', r"\\\\")
        .replace('"', r#"\\""#)
        .replace('$', r"\\$")
        .replace('`', r"\\`")
        .replace('%', "%%");
    let entry = LAUNCHER.replacen("Exec=somasim-studio", &format!("Exec=\"{executable}\""), 1);

    let icon = data
        .join("icons/hicolor/128x128/apps")
        .join(format!("{app_id}.png"));
    // Point GNOME directly at the file so a freshly written icon doesn't depend on a theme cache.
    let icon_path = icon.to_str().context("Studio icon path is not UTF-8")?;
    ensure!(
        !icon_path.chars().any(char::is_control),
        "Studio icon path contains control characters"
    );
    let icon_value = icon_path.replace('\\', r"\\");
    let entry = entry.replacen("Icon=somasim-studio", &format!("Icon={icon_value}"), 1);
    write_if_changed(&icon, ICON)?;
    write_if_changed(&launcher, format!("{entry}{entry_suffix}").as_bytes())
}

fn remove_dev_entry(path: &Path) -> Result<()> {
    if fs::read_to_string(path).is_ok_and(|entry| entry.lines().any(|line| line == DEV_ENTRY)) {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Publish replacements atomically and avoid desktop database churn on normal startup.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<()> {
    if fs::read(path).is_ok_and(|existing| existing == bytes) {
        return Ok(());
    }
    let parent = path
        .parent()
        .context("desktop file has no parent directory")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}
