//! Expose project authoring operations without coupling archive handling to the CLI.
//! Validation and execution still go through the shared runtime.

use anyhow::Result;
use clap::Subcommand;
use somasim_project::Project;
use somasim_runtime::ModelInput;
use std::path::PathBuf;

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
            // Read drafts through the shared loader and let the project API protect the destination.
            Self::Pack { model, output } => {
                Project::new(ModelInput::read_soma(&model)?.source).create(&output)
            }
            Self::Source { project } => {
                // Leave captured stdout usable as an editable source file.
                print!("{}", Project::open(&project)?.model);
                Ok(())
            }
            Self::Update { project, model } => {
                // Keep the container metadata while replacing the authored text.
                let mut archive = Project::open(&project)?;
                // Use the same UTF-8 source boundary as creation and execution.
                archive.model = ModelInput::read_soma(&model)?.source;
                // Publish the edit atomically while retaining the existing manifest.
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
