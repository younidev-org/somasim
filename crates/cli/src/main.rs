//! Headless entry point for the biological simulator shared with Studio.

use anyhow::Result;
use clap::{Parser, Subcommand};
use somasim_model::Sources;
use somasim_runtime::{Run, Status, validate_sources};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Parser)]
#[command(
    version,
    about = "Run 3D biological cell simulations from SomaSim YAML"
)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Check schema, units, references, and supported cell behaviors.
    Validate { model: PathBuf },
    /// Simulate a model and export its results to a new run directory.
    Run {
        model: PathBuf,
        output: PathBuf,
        /// Use the first condition in experiment.yaml if omitted.
        #[arg(long)]
        condition: Option<String>,
    },
    /// Stop an active simulation.
    Stop { run: PathBuf },
    /// Print the saved run record and optionally its most recent logs.
    Inspect {
        run: PathBuf,
        #[arg(long)]
        logs: bool,
    },
}

/// Dispatch the requested model or run operation to the shared runtime. For execution, turn
/// Ctrl+C into a cooperative interrupt so the process can persist a cancelled status before
/// exiting.
fn main() -> Result<()> {
    match Cli::parse().command {
        Action::Validate { model } => {
            let model = validate_sources(&Sources::read(&model)?)?;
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
            let run = Run::prepare(&output, &Sources::read(&model)?, condition.as_deref())?;
            eprintln!("Run directory: {}", run.path().display());
            run.execute(&interrupt)?;
            println!("Results saved to {}", run.path().join("results").display());
        }
        Action::Stop { run } => Run::open(&run)?.stop()?,
        Action::Inspect { run, logs } => {
            let run = Run::open(&run)?;
            let record = run.record()?;
            println!("{}", serde_json::to_string_pretty(&record)?);
            if logs && record.status != Status::Prepared {
                eprint!("{}", run.logs()?);
            }
        }
    }
    Ok(())
}
