//! Load standalone Soma and legacy YAML at the shared runtime boundary. Keep
//! source text until validation and archiving have both used the same bytes.

use crate::{validate_model, validate_sources};
use anyhow::{Context, Result};
// Match the solver's stable category while keeping source locations out of the core.
use somasim_core::diagnostic::{Diagnostic as EngineDiagnostic, DiagnosticCode};
// Reuse the language's byte-span and compact rendering conventions.
use somasim_language::Diagnostic;
use somasim_model::Sources;
// Load portable project entries before passing source to the ordinary Soma parser.
use somasim_project::{EXTENSION, Project};
use somasim_validator::ValidatedModel;
use std::{fmt, fs, path::Path};

/// Archive name independent of the source file's original path.
pub(crate) const SOMA_SOURCE_FILE: &str = "model.soma";

/// Diagnostics rejected from one Soma document. Keep the original text once
/// so callers can resolve all primary and related byte ranges against it.
// The error can travel through anyhow before the CLI chooses its rendering.
#[derive(Debug)]
pub struct SomaSourceError {
    /// Diagnostics in source order, sharing the same document.
    pub diagnostics: Vec<Diagnostic>,
    /// Exact UTF-8 document that every span in the report indexes.
    pub source: String,
    /// Human-readable filename without a machine-specific path.
    pub label: String,
}

// Retain a compact rendering when the caller has no source report renderer.
impl fmt::Display for SomaSourceError {
    /// Render primary locations and stable codes for logs and other callers.
    ///
    /// # Parameters
    /// - `self`: Error tied to the stored bytes and filename.
    /// - `formatter`: Destination for the compact diagnostic text.
    ///
    /// # Returns
    /// Success after writing one compact line per diagnostic.
    ///
    /// # Errors
    /// Returns the formatter's error if it rejects the text.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keep the compact format available without depending on the terminal renderer.
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            // Separate failures without appending a blank line to the run log.
            if index > 0 {
                // Start the next compact diagnostic on its own line.
                writeln!(formatter)?;
            }
            // Use the original document to derive a one-based location for this error.
            formatter.write_str(&diagnostic.render(&self.source, &self.label))?;
        }
        // The caller's formatter now contains the complete ordered report.
        Ok(())
    }
}

// Preserve structured source context when errors pass through anyhow.
impl std::error::Error for SomaSourceError {}

/// Authored standalone source selected by the runtime's path entry point.
pub enum ModelInput {
    /// Existing directory model with three verbatim documents.
    Yaml(Sources),
    /// Standalone Soma document captured before validation or archiving.
    Soma {
        /// Verbatim authored UTF-8 text.
        source: String,
        /// File name used in diagnostics, without a machine-specific path.
        label: String,
    },
}

impl ModelInput {
    /// Read one source input so checking and preparation consume the same text.
    ///
    /// # Parameters
    /// - `path`: A `.somaproj` archive, standalone `.soma` file, or legacy YAML model directory.
    ///
    /// # Returns
    /// Owned source documents for shared validation.
    ///
    /// # Errors
    /// Returns file read errors, including invalid UTF-8.
    pub fn read(path: &Path) -> Result<Self> {
        // A project is a source container. Execution still consumes ordinary Soma text.
        if !path.is_dir()
            && path
                .extension()
                .is_some_and(|extension| extension == EXTENSION)
        {
            let project = Project::open(path)?;
            // Cite the model entry without coupling the diagnostic to an absolute path.
            let label = format!(
                "{}/{}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                project.model_name()
            );
            return Ok(Self::Soma {
                source: project.model,
                label,
            });
        }
        // Existing directories keep their YAML semantics even with a .soma suffix.
        if !path.is_dir()
            && path
                .extension()
                .is_some_and(|extension| extension == "soma")
        {
            Self::read_soma(path)
        } else {
            Ok(Self::Yaml(Sources::read(path)?))
        }
    }

    /// Read a known Soma file without guessing its format. Use this for
    /// archived runs whose version metadata has already selected Soma.
    ///
    /// # Parameters
    /// - `path`: Source file to read as UTF-8.
    ///
    /// # Returns
    /// The verbatim source and its filename for diagnostics.
    ///
    /// # Errors
    /// Returns file read failures, including a directory or invalid UTF-8.
    pub(crate) fn read_soma(path: &Path) -> Result<Self> {
        let source =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        // Source diagnostics and records do not need the author's absolute path.
        let label = path.file_name().map_or_else(
            || SOMA_SOURCE_FILE.into(),
            |name| name.to_string_lossy().into_owned(),
        );
        Ok(Self::Soma { source, label })
    }

    /// Use identical model and engine limits once the input has been decoded.
    ///
    /// # Parameters
    /// - `self`: Authored documents previously loaded or captured by a caller.
    ///
    /// # Returns
    /// The validated shared model for world construction.
    ///
    /// # Errors
    /// Returns source diagnostics or shared schema and numerical validation errors.
    pub fn validate(&self) -> Result<ValidatedModel> {
        // Both source formats eventually use the same numerical and capacity checks.
        match self {
            // YAML already identifies its model properties in shared validation messages.
            Self::Yaml(sources) => validate_sources(sources),
            // Keep the source span while lowering the model into canonical units.
            Self::Soma { source, label } => {
                // Snapshot the document only when an error needs to outlive this input.
                let source_error = |diagnostics| SomaSourceError {
                    // Keep recovered parser errors and related labels structured until presentation.
                    diagnostics,
                    // Retain the exact source bytes used to construct these ranges.
                    source: source.clone(),
                    // Report the filename without embedding a machine-specific path.
                    label: label.clone(),
                };
                // Keep every recovered parser diagnostic before rejecting the source.
                let parsed = somasim_language::parse_model_with_diagnostics(source)
                    // Keep syntax and lowering errors in the same report format as mapped solver errors.
                    .map_err(source_error)?;
                // Map only solver errors whose source span is known.
                validate_model(parsed.model).map_err(|error| {
                    // Use the typed code so changes to YAML paths or messages cannot break the mapping.
                    if let Some(diagnostic) = error.downcast_ref::<EngineDiagnostic>()
                        // The explicit transport solver checks diffusion, decay, and timestep together.
                        && diagnostic.code == DiagnosticCode::UnstableTransport
                    {
                        // Send the source label and exact range to the caller without a YAML path.
                        return source_error(vec![
                            // Preserve the engine's stable identifier and describe the Soma constraint.
                            Diagnostic {
                                // Expose the same code as the numerical check.
                                code: diagnostic.code.as_str(),
                                // Label the authored quantity rather than the entire experiment.
                                span: parsed.time_step_span,
                                // Explain a joint constraint rather than assigning blame to one coefficient.
                                message: "The time step makes explicit field transport unstable at the configured diffusion, decay, and grid resolution.".into(),
                                // This mapping identifies the timestep and has no field declaration span.
                                related: Vec::new(),
                                // Suggest a correction that preserves the model's other settings.
                                help: Some("Reduce the time step for the current fields and grid."),
                            },
                        ])
                        // Leave presentation to the caller handling this error.
                        .into();
                    }
                    // Keep underlying detail for checks without an authored span mapping.
                    error.context(format!("validating {label}"))
                })
            }
        }
    }
}
