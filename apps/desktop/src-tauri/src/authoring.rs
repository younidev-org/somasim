//! Studio's model feedback boundary. Keep source byte spans intact until the editor
//! converts them to its own coordinates and use the runtime for seeded placement.
use crate::{Ipc, ipc};
use serde::Serialize;
use somasim_runtime::{ModelInput, PlacementPreview, SomaSourceError};
use std::ops::Range;

/// Labeled UTF-8 range into the exact source sent by the editor.
#[derive(Serialize)]
pub(super) struct Related {
    span: Range<usize>,
    label: &'static str,
}

/// Error information shared with Monaco's marker adapter.
#[derive(Serialize)]
pub(super) struct Issue {
    code: &'static str,
    span: Range<usize>,
    message: String,
    help: Option<&'static str>,
    related: Vec<Related>,
}

/// Structured validation reply for a document that can remain editable on error.
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum Validation {
    /// Conditions preserve the source's default selection order.
    Valid {
        conditions: Vec<String>,
        /// Number of transitions and their duration in physical minutes.
        steps: u32,
        time_step_min: f64,
        /// Total initial agents across the declared populations.
        founders: u64,
    },
    /// Source diagnostics are displayed against the original editor text.
    Invalid { issues: Vec<Issue> },
}

/// Validate the current buffer and retain primary and related source ranges.
///
/// # Parameters
/// - `source`: The complete or incomplete draft as UTF-8.
///
/// # Returns
/// Authored condition names or diagnostics tied to the submitted draft.
///
/// # Errors
/// Reports runtime validation failures without a mapped source location.
#[tauri::command]
pub(super) fn validate_model(source: String) -> Ipc<Validation> {
    let input = ModelInput {
        source,
        label: "model.soma".into(),
    };
    // Preserve the shared diagnostic category and all same-document locations.
    match input.validate() {
        Ok(model) => Ok(Validation::Valid {
            steps: model.experiment.steps,
            time_step_min: model.experiment.time_step_min,
            founders: model
                .cells
                .populations
                .iter()
                .map(|p| u64::from(p.count))
                .sum(),
            conditions: model
                .experiment
                .conditions
                .iter()
                .map(|entry| entry.id.clone())
                .collect(),
        }),
        Err(error) => match error.downcast::<SomaSourceError>() {
            Ok(error) => Ok(Validation::Invalid {
                issues: error
                    .diagnostics
                    .into_iter()
                    .map(|entry| Issue {
                        code: entry.code,
                        span: entry.span,
                        message: entry.message,
                        help: entry.help,
                        related: entry
                            .related
                            .into_iter()
                            .map(|other| Related {
                                span: other.span,
                                label: other.label,
                            })
                            .collect(),
                    })
                    .collect(),
            }),
            Err(error) => ipc(Err(error)),
        },
    }
}

/// Return the engine's founder and region data without starting or recording a run.
///
/// # Parameters
/// - `source`: Soma buffer to validate before seeding.
/// - `condition`: Selected condition from the shared validator.
///
/// # Returns
/// Renderable placement and named regions in micrometers.
///
/// # Errors
/// Reports validation, initialization, or worker failures.
#[tauri::command]
pub(super) async fn preview_model(source: String, condition: String) -> Ipc<PlacementPreview> {
    // Large seed populations and field grids must not block the desktop event loop.
    tauri::async_runtime::spawn_blocking(move || {
        let input = ModelInput {
            source,
            label: "model.soma".into(),
        };
        ipc(input.preview(Some(&condition)))
    })
    .await
    .map_err(|error| format!("preview worker: {error}"))?
}
