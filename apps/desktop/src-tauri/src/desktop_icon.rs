//! Register the portable AppImage with the current Linux desktop.

use anyhow::{Context, Result, ensure};
use std::{env, fs, io::Write, path::Path};

const ICON: &[u8] = include_bytes!("../icons/icon.png");
const LAUNCHER: &str = include_str!("../packaging/dev.somasim.studio.desktop");
const MANAGED_ENTRY: &str = "X-SomaSim-AppImage=true";

/// Install or refresh the user launcher for the current AppImage. Wayland resolves
/// the window icon by GTK application ID through the desktop's launcher database.
pub(super) fn register_appimage(app_id: &str) -> Result<()> {
    let Some(path) = env::var_os("APPIMAGE") else {
        return Ok(());
    };
    let path = Path::new(&path);
    ensure!(
        path.is_absolute() && path.is_file(),
        "invalid AppImage path"
    );
    let executable = path.to_str().context("AppImage path is not UTF-8")?;
    ensure!(
        !executable.chars().any(char::is_control),
        "AppImage path contains control characters"
    );

    let data = gtk::glib::user_data_dir();
    let launcher = data.join("applications").join(format!("{app_id}.desktop"));
    if launcher.exists()
        && !fs::read_to_string(&launcher)?
            .lines()
            .any(|line| line == MANAGED_ENTRY)
    {
        return Ok(());
    }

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
    let entry = entry.replacen("Icon=somasim-studio", &format!("Icon={app_id}"), 1);
    write_if_changed(&icon, ICON)?;
    write_if_changed(&launcher, format!("{entry}{MANAGED_ENTRY}\n").as_bytes())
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
