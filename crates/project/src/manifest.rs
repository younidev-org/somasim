//! Validate the portable metadata before reading or writing a model entry.
//! Archive-relative names have the same interpretation on every host.

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use somasim_language::LANGUAGE_VERSION;

/// Required ZIP entry for the metadata.
pub(super) const MANIFEST_NAME: &str = "soma.toml";
/// Default model entry in a newly created project.
const DEFAULT_MODEL_NAME: &str = "model.soma";
/// Version for the two-entry archive contract.
const FORMAT_VERSION: u32 = 1;

/// Versioned project metadata stored as TOML.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    /// Version of the ZIP entry layout.
    format_version: u32,
    /// Version understood by the Soma parser.
    language_version: u32,
    /// Name of the sole model entry at the archive root.
    pub model: String,
}

impl Default for Manifest {
    /// Choose current versions and a stable archive entry name for a new project.
    ///
    /// # Returns
    /// Metadata for a newly packed project.
    fn default() -> Self {
        Self {
            // Container compatibility evolves independently from the parser.
            format_version: FORMAT_VERSION,
            // Use the grammar supported by this build.
            language_version: LANGUAGE_VERSION,
            // The source's original filesystem path is irrelevant to portability.
            model: DEFAULT_MODEL_NAME.into(),
        }
    }
}

impl Manifest {
    /// Check compatibility and require a portable root-level entry name.
    ///
    /// # Parameters
    /// - `self`: Metadata decoded from a project archive or generated locally.
    ///
    /// # Returns
    /// Success when the model entry can be read or written as declared.
    ///
    /// # Errors
    /// Reports unsupported versions or an invalid model filename.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.format_version == FORMAT_VERSION,
            "unsupported project format version {} (expected {FORMAT_VERSION})",
            self.format_version
        );
        ensure!(
            self.language_version == LANGUAGE_VERSION,
            "unsupported project language version {} (expected {LANGUAGE_VERSION})",
            self.language_version
        );
        // A portable archive name has no path separators, drive prefix, or control bytes.
        ensure!(
            self.model.strip_suffix(".soma").is_some_and(|stem| {
                !stem.trim().is_empty()
                    && stem.chars().all(|ch| {
                        !ch.is_control()
                            && !matches!(ch, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
                    })
            }),
            "invalid project model path {:?}, expected a root-level .soma filename",
            self.model
        );
        Ok(())
    }
}
