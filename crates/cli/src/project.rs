//! Expose project authoring operations without coupling archive handling to the CLI.
//! Validation and execution still go through the shared runtime.

use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use somasim_project::Project;
use somasim_runtime::ModelInput;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Operations on the archive and its one authored model.
#[derive(Subcommand)]
pub(super) enum Action {
    /// Pack a standalone model into a new archive.
    Pack {
        /// UTF-8 model file to embed verbatim.
        model: PathBuf,
        /// New .somaproj path.
        output: PathBuf,
    },
    /// Print the authored source for editing.
    Source {
        /// Project archive to read.
        project: PathBuf,
    },
    /// Save edited source back into an existing archive.
    Update {
        /// Project archive to update.
        project: PathBuf,
        /// Edited UTF-8 model file.
        model: PathBuf,
    },
    /// Insert a versioned template into the model and validate the edit.
    AddTemplate {
        /// Project archive to update.
        project: PathBuf,
        /// One of spherical-cell-v1, tumor-v1, bacterium-v1, or oxygen-response-v1.
        template: String,
    },
}

impl Action {
    /// Apply the requested project authoring operation.
    ///
    /// # Parameters
    /// - `self`: Command and its model or archive paths.
    ///
    /// # Returns
    /// Success after reading or publishing the requested archive.
    ///
    /// # Errors
    /// Reports missing, invalid, or unwritable project inputs and invalid template edits.
    pub(super) fn execute(self) -> Result<()> {
        match self {
            // Reserve a new archive without replacing an existing project.
            Self::Pack { model, output } => Project::new(read_source(&model)?).create(&output),
            Self::Source { project } => {
                // Leave captured stdout usable as an editable source file.
                print!("{}", Project::open(&project)?.model);
                Ok(())
            }
            Self::Update { project, model } => {
                // Keep the container metadata while replacing the authored text.
                let mut archive = Project::open(&project)?;
                archive.model = read_source(&model)?;
                archive.save(&project)
            }
            Self::AddTemplate { project, template } => {
                let mut archive = Project::open(&project)?;
                archive.insert_template(&template)?;
                // A conflicting declaration or missing field should leave the original project intact.
                ModelInput {
                    source: archive.model.clone(),
                    label: archive.model_name().into(),
                }
                .validate()?;
                archive.save(&project)
            }
        }
    }
}

/// Read a standalone model as originally authored.
///
/// # Parameters
/// - `path`: File to read as UTF-8.
///
/// # Returns
/// Verbatim text for embedding in a project.
///
/// # Errors
/// Reports file access and encoding failures.
fn read_source(path: &Path) -> Result<String> {
    ensure!(
        path.extension().is_some_and(|ext| ext == "soma"),
        "expected a .soma source file"
    );
    fs::read_to_string(path).with_context(|| format!("reading model {}", path.display()))
}
