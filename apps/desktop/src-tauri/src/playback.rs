//! Deliver archived datasets to vtk.js without encoding their bytes as JSON.

use crate::{Ipc, ipc};
use somasim_runtime::{Frame, PlaybackAssets, Results, Run};
use std::path::PathBuf;
use tauri::ipc::Response;

/// Keep archive I/O and JSON decoding off the webview event loop for all playback requests.
async fn read_run<T: Send + 'static>(
    path: PathBuf,
    read: impl FnOnce(Run) -> anyhow::Result<T> + Send + 'static,
) -> Ipc<T> {
    tauri::async_runtime::spawn_blocking(move || ipc(Run::open(&path).and_then(read)))
        .await
        .map_err(|error| format!("playback worker: {error}"))?
}

/// Read the finalized timeline for playback and comparison.
#[tauri::command]
pub(super) async fn results(path: PathBuf) -> Ipc<Results> {
    read_run(path, |run| run.results()).await
}

/// Load a historical JSON frame using its published step, which can differ from its slider index.
#[tauri::command]
pub(super) async fn snapshot(path: PathBuf, step: u32) -> Ipc<Frame> {
    read_run(path, move |run| run.frame(step)).await
}

/// Return the saved run's static overlays and field choices.
///
/// # Parameters
/// - `path`: User-selected completed run directory.
///
/// # Errors
/// Reports unavailable or incompatible run assets.
#[tauri::command]
pub(super) async fn playback_assets(path: PathBuf) -> Ipc<PlaybackAssets> {
    read_run(path, |run| run.playback_assets()).await
}

/// Read the requested exported snapshot off the desktop event loop.
///
/// # Parameters
/// - `path`: User-selected completed run directory.
/// - `step`: Published snapshot step.
/// - `field`: Field name, or omission for the cell dataset.
///
/// # Returns
/// Unmodified export bytes. An empty response selects the historical JSON cell fallback.
///
/// # Errors
/// Reports an unavailable step, field, or export.
#[tauri::command]
pub(super) async fn playback_dataset(
    path: PathBuf,
    step: u32,
    field: Option<String>,
) -> Ipc<Response> {
    let bytes = read_run(path, move |run| {
        run.playback_dataset(step, field.as_deref())
    })
    .await?;
    Ok(Response::new(bytes.unwrap_or_default()))
}
