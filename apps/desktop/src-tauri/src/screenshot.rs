//! Publish captured PNGs to the user-selected destination.

use crate::{Ipc, ipc};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ScreenshotSave {
    Saved,
    Exists,
}

/// Save a completed capture, replacing the destination only after confirmation.
///
/// # Parameters
/// - `path`: User-selected PNG destination.
/// - `bytes`: Encoded PNG from Studio's screenshot canvas.
/// - `overwrite`: Whether the user confirmed replacing the selected path.
///
/// # Errors
/// Reports unsupported destinations, invalid image signatures, and write failures.
#[tauri::command]
pub(super) async fn save_screenshot(
    path: PathBuf,
    bytes: Vec<u8>,
    overwrite: bool,
) -> Ipc<ScreenshotSave> {
    tauri::async_runtime::spawn_blocking(move || ipc(write_png(&path, &bytes, overwrite)))
        .await
        .map_err(|error| format!("screenshot worker: {error}"))?
}

fn write_png(path: &Path, bytes: &[u8], overwrite: bool) -> Result<ScreenshotSave> {
    ensure!(
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png")),
        "the screenshot destination must end in .png"
    );
    ensure!(
        bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "expected a PNG screenshot"
    );
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("opening the destination folder {}", parent.display()))?;
    temp.write_all(bytes).context("writing the screenshot")?;
    let result = if overwrite {
        temp.persist(path)
    } else {
        temp.persist_noclobber(path)
    };
    match result {
        Err(error) if !overwrite && error.error.kind() == ErrorKind::AlreadyExists => {
            Ok(ScreenshotSave::Exists)
        }
        result => {
            result.with_context(|| format!("saving the screenshot to {}", path.display()))?;
            Ok(ScreenshotSave::Saved)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ScreenshotSave, write_png};

    #[test]
    fn invalid_or_duplicate_capture_does_not_replace_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("view.png");
        let bytes = b"\x89PNG\r\n\x1a\nfirst";
        let replacement = b"\x89PNG\r\n\x1a\nsecond";
        assert!(write_png(&output, b"invalid", false).is_err());
        assert!(!output.exists());
        assert_eq!(
            write_png(&output, bytes, false).unwrap(),
            ScreenshotSave::Saved
        );
        assert_eq!(
            write_png(&output, replacement, false).unwrap(),
            ScreenshotSave::Exists
        );
        assert_eq!(std::fs::read(&output).unwrap(), bytes);
        assert_eq!(
            write_png(&output, replacement, true).unwrap(),
            ScreenshotSave::Saved
        );
        assert_eq!(std::fs::read(&output).unwrap(), replacement);
        assert!(write_png(&directory.path().join("view.txt"), bytes, false).is_err());
    }
}
