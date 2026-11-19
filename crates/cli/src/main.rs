//! Headless entry point for the biological simulator shared with Studio.

// Keep terminal formatting separate from command dispatch and the runtime.
mod diagnostics;
// Keep portable project commands out of simulation dispatch.
mod project;

use anyhow::Result;
use clap::{Parser, Subcommand};
use somasim_runtime::{ModelInput, Run, Status};
use std::{
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Parser)]
#[command(
    version,
    about = "Run 3D biological cell simulations from .soma files or .somaproj archives"
)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Create or edit a portable Soma project.
    Project {
        /// Project authoring operation.
        #[command(subcommand)]
        action: project::Action,
    },
    /// Check schema, units, references, and supported cell behaviors.
    Validate { model: PathBuf },
    /// Simulate a model and export its results to a new run directory.
    Run {
        model: PathBuf,
        output: PathBuf,
        /// Use the first declared condition if omitted.
        #[arg(long)]
        condition: Option<String>,
    },
    /// Stop an active simulation.
    Stop { run: PathBuf },
    /// Reopen the saved run record or its completed result timeline.
    Inspect {
        run: PathBuf,
        #[arg(long)]
        logs: bool,
        /// Print the version-checked result timeline instead of the run metadata.
        #[arg(long)]
        results: bool,
    },
}

/// Run the CLI and render a command failure exactly once at the terminal boundary.
///
/// # Returns
/// Success for a completed command, or the failure exit code after reporting the error.
fn main() -> ExitCode {
    // Dispatch all commands through the shared runtime where applicable.
    match dispatch() {
        // A completed command can exit normally.
        Ok(()) => ExitCode::SUCCESS,
        // Print the error with any source information provided by the runtime.
        Err(error) => {
            // Use a source excerpt when available and the ordinary error chain otherwise.
            diagnostics::print(error);
            // Commands can distinguish rejected runs from successful completions.
            ExitCode::FAILURE
        }
    }
}

/// Dispatch the requested model or run operation to the shared runtime. For execution, turn
/// Ctrl+C into a cooperative interrupt so the process can persist a cancelled status before
/// exiting.
///
/// # Returns
/// Success after completing the selected runtime operation.
///
/// # Errors
/// Returns file, model validation, or run errors to the CLI diagnostic boundary.
fn dispatch() -> Result<()> {
    match Cli::parse().command {
        Action::Project { action } => action.execute()?,
        Action::Validate { model } => {
            let model = ModelInput::read(&model)?.validate()?;
            println!(
                "Valid model with {} populations and {} conditions.",
                model.cells.populations.len(),
                model.experiment.conditions.len()
            );
        }
        Action::Run {
            model,
            output,
            condition,
        } => {
            let interrupt = Arc::new(AtomicBool::new(false));
            let handler = Arc::clone(&interrupt);
            ctrlc::set_handler(move || handler.store(true, Ordering::Relaxed))?;
            let input = ModelInput::read(&model)?;
            let run = Run::prepare_input(&output, &input, condition.as_deref())?;
            eprintln!("Run directory: {}", run.path().display());
            run.execute(&interrupt)?;
            println!("Results saved to {}", run.path().join("results").display());
        }
        Action::Stop { run } => Run::open(&run)?.stop()?,
        Action::Inspect { run, logs, results } => {
            // Open the same archived run used by Studio, without creating a new simulation.
            let run = Run::open(&run)?;
            let record = run.record()?;
            if results {
                // Validate playback compatibility before emitting a timeline to stdout.
                println!("{}", serde_json::to_string_pretty(&run.results()?)?);
            } else {
                // Keep metadata available independently of the completed result format.
                println!("{}", serde_json::to_string_pretty(&record)?);
            }
            if logs && record.status != Status::Prepared {
                // Keep progress text separate so both output modes remain machine-readable.
                eprint!("{}", run.logs()?);
            }
        }
    }
    Ok(())
}
