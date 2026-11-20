//! Deliver archived datasets to vtk.js without encoding their bytes as JSON.

use crate::{Ipc, ipc};
use somasim_runtime::{PlaybackAssets, Run};
use std::path::PathBuf;
use tauri::ipc::Response;

/// Return the saved run's static overlays and field choices.
///
/// # Parameters
/// - `path`: User-selected completed run directory.
///
/// # Errors
/// Reports unavailable or incompatible run assets.
#[tauri::command]
pub(super) async fn playback_assets(path: PathBuf) -> Ipc<PlaybackAssets> {
    tauri::async_runtime::spawn_blocking(move || {
        ipc(Run::open(&path).and_then(|run| run.playback_assets()))
    })
    .await
    .map_err(|error| format!("playback worker: {error}"))?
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
    tauri::async_runtime::spawn_blocking(move || {
        ipc(Run::open(&path)
            .and_then(|run| run.playback_dataset(step, field.as_deref()))
            .map(|bytes| Response::new(bytes.unwrap_or_default())))
    })
    .await
    .map_err(|error| format!("playback worker: {error}"))?
}
