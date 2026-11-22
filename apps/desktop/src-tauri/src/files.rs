//! Desktop file selection and copying for Studio. Dialogs return paths without
//! granting webview filesystem access. Model and run commands still validate them.

use crate::{Ipc, ipc};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use somasim_project::EXTENSION;
use somasim_runtime::Run;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::WebviewWindow;
use tauri_plugin_dialog::DialogExt;

/// Each intent has a fixed title, selection mode, and file filter.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum FileIntent {
    /// Choose a standalone source file or project archive.
    OpenModel,
    /// Create a new project archive.
    NewProject,
    /// Save a project archive or standalone copy.
    SaveModel,
    /// Save a PNG snapshot of the current viewport.
    SavePng,
    /// Select the directory containing a saved run record.
    OpenRun,
    /// Select a parent directory for an independent VTK copy.
    ExportDirectory,
}

/// Show a native picker owned by the requesting Studio window.
///
/// # Parameters
/// - `window`: Native parent window for modality and focus restoration.
/// - `intent`: Allowed operation and expected path format.
/// - `current`: Optional current path to seed the starting location.
///
/// # Returns
/// The chosen local path or absence when the picker is cancelled.
///
/// # Errors
/// Reports failure to return a local path or to complete the dialog worker.
#[tauri::command]
pub(super) async fn choose_path(
    window: WebviewWindow,
    intent: FileIntent,
    current: Option<PathBuf>,
) -> Ipc<Option<PathBuf>> {
    // The plugin presents on the main thread. Wait for completion off that thread.
    tauri::async_runtime::spawn_blocking(move || {
        ipc(select_path(window, intent, current.as_deref()))
    })
    .await
    .map_err(|error| format!("file picker worker: {error}"))?
}

/// Configure a platform dialog with a mode appropriate to the requested intent.
///
/// # Parameters
/// - `window`: Native parent of the picker.
/// - `intent`: Operation controlling filters and defaults.
/// - `current`: Existing directory or path whose parent can seed the picker.
///
/// # Returns
/// A normalized local path if confirmed, including a default extension for saves.
///
/// # Errors
/// Reports a selection that cannot be represented as a local filesystem path.
fn select_path(
    window: WebviewWindow,
    intent: FileIntent,
    current: Option<&Path>,
) -> Result<Option<PathBuf>> {
    let mut dialog = window.dialog().file().set_parent(&window);
    // Skip non-existing directories and leave the platform's starting folder in control.
    if let Some(directory) = current
        .and_then(|path| {
            if path.is_dir() {
                Some(path)
            } else {
                path.parent()
            }
        })
        .filter(|directory| directory.is_dir())
    {
        dialog = dialog.set_directory(directory);
    }

    // Default to an archive, while preserving the source format for standalone copies.
    let extension = if current
        .and_then(Path::extension)
        .is_some_and(|ext| ext == "soma")
    {
        "soma"
    } else {
        EXTENSION
    };
    let (picked, default_extension) = match intent {
        FileIntent::OpenModel => (
            dialog
                .set_title("Open Soma model")
                .add_filter("Soma models", &[EXTENSION, "soma"])
                .blocking_pick_file(),
            None,
        ),
        FileIntent::NewProject => (
            dialog
                .set_title("New Soma project")
                .add_filter("Soma project", &[EXTENSION])
                .set_file_name("model.somaproj")
                .blocking_save_file(),
            Some(EXTENSION),
        ),
        FileIntent::SaveModel => (
            dialog
                .set_title("Save model as")
                .add_filter("Soma models", &[EXTENSION, "soma"])
                .set_file_name(format!("model-copy.{extension}"))
                .blocking_save_file(),
            Some(extension),
        ),
        FileIntent::SavePng => (
            dialog
                .set_title("Save screenshot")
                .add_filter("PNG image", &["png"])
                .set_file_name("somasim-snapshot.png")
                .blocking_save_file(),
            Some("png"),
        ),
        FileIntent::OpenRun => (
            dialog.set_title("Open saved run").blocking_pick_folder(),
            None,
        ),
        FileIntent::ExportDirectory => (
            dialog
                .set_title("Choose a folder for VTK exports")
                .blocking_pick_folder(),
            None,
        ),
    };
    // Treat cancellation as ordinary absence and keep the form open.
    picked
        .map(|selection| {
            let mut path = selection
                .into_path()
                .context("the selection is not a local path")?;
            // Some platforms do not add an extension when only a base name is entered.
            if let Some(extension) = default_extension
                && path.extension().is_none()
            {
                path.set_extension(extension);
            }
            Ok(path)
        })
        .transpose()
}

/// Copy a completed run's VTK folder to a unique directory under a chosen parent.
///
/// # Parameters
/// - `path`: Saved run directory with a completed record.
/// - `destination`: Existing local directory containing the new copy.
///
/// # Returns
/// Path of the independent copy, with time-series relative paths preserved.
///
/// # Errors
/// Reports missing exports, invalid destinations, or a filesystem copy error.
#[tauri::command]
pub(super) async fn copy_exports(path: PathBuf, destination: PathBuf) -> Ipc<PathBuf> {
    tauri::async_runtime::spawn_blocking(move || ipc(copy_run_exports(&path, &destination)))
        .await
        .map_err(|error| format!("export worker: {error}"))?
}

/// Copy ordinary VTK files and subdirectories, keeping the source immutable.
///
/// # Parameters
/// - `path`: Saved run directory checked by the runtime.
/// - `destination`: Parent selected in Studio.
///
/// # Returns
/// A unique output directory preserved after the complete copy succeeds.
///
/// # Errors
/// Rejects unavailable exports, copies inside the source tree, and unreadable data.
fn copy_run_exports(path: &Path, destination: &Path) -> Result<PathBuf> {
    let run = Run::open(path)?;
    let source = run
        .exports()?
        .canonicalize()
        .context("finding VTK exports")?;
    ensure!(
        source.starts_with(run.path()),
        "VTK exports must belong to the run"
    );
    let parent = destination
        .canonicalize()
        .context("finding the export destination")?;
    ensure!(
        !parent.starts_with(&source),
        "choose a destination outside the original VTK folder"
    );
    // Reserve a new folder without touching existing files. On failure the partial copy is dropped.
    let copy = tempfile::Builder::new()
        .prefix("somasim-vtk-")
        .tempdir_in(parent)
        .context("creating the VTK destination folder")?;
    copy_directory(&source, copy.path()).context("copying VTK exports")?;
    Ok(copy.keep())
}

/// Copy a directory tree while preserving relative VTK series references.
///
/// # Parameters
/// - `source`: Directory to read.
/// - `destination`: Fresh directory to populate.
///
/// # Returns
/// Success after all the source entries have been copied.
///
/// # Errors
/// Rejects links and special files and reports read or write failures.
fn copy_directory(source: &Path, destination: &Path) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        // Inspect the entry itself. Run data must not copy files through symlink paths.
        let kind = entry.file_type()?;
        let target = destination.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir(&target)?;
            copy_directory(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        } else {
            anyhow::bail!("unsupported VTK export entry: {}", entry.path().display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::copy_directory;
    use std::fs;

    /// Preserve the relative paths used by a VTK collection when its folder is copied.
    #[test]
    fn copies_nested_series_without_touching_the_source() {
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("original");
        let target = fixture.path().join("copy");
        fs::create_dir_all(source.join("frames")).unwrap();
        fs::create_dir(&target).unwrap();
        let series = b"<DataSet file=\"frames/cell.vtp\"/>";
        fs::write(source.join("series.pvd"), series).unwrap();
        fs::write(source.join("frames/cell.vtp"), b"frame").unwrap();

        copy_directory(&source, &target).unwrap();

        assert_eq!(fs::read(target.join("series.pvd")).unwrap(), series);
        assert_eq!(fs::read(target.join("frames/cell.vtp")).unwrap(), b"frame");
        assert_eq!(fs::read(source.join("series.pvd")).unwrap(), series);
    }
}
