//! Load standalone Soma and legacy YAML at the shared runtime boundary. Keep
//! source text until validation and archiving have both used the same bytes.

use crate::{validate_model, validate_sources};
use anyhow::{Context, Result, anyhow};
use somasim_model::Sources;
use somasim_validator::ValidatedModel;
use std::{fs, path::Path};

/// Archive name independent of the source file's original path.
pub(crate) const SOMA_SOURCE_FILE: &str = "model.soma";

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
    /// - `path`: Standalone `.soma` file or legacy YAML model directory.
    ///
    /// # Returns
    /// Owned source documents for shared validation.
    ///
    /// # Errors
    /// Returns file read errors, including invalid UTF-8.
    pub fn read(path: &Path) -> Result<Self> {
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
        match self {
            Self::Yaml(sources) => validate_sources(sources),
            Self::Soma { source, label } => {
                let model = somasim_language::parse_model(source)
                    .map_err(|diagnostic| anyhow!(diagnostic.render(source, label)))?;
                validate_model(model).with_context(|| format!("validating {label}"))
            }
        }
    }
}
