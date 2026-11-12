//! Headless entry point for the same SomaSim services used by the desktop app.

use anyhow::{Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use somasim_compiler::generate;
use somasim_model::{Model, Sources};
use somasim_runtime::{Engine, Run, Status};
use somasim_validator::validate;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Parser)]
#[command(version, about = "Run 3D cell simulations from SomaSim YAML")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Clone, Copy, ValueEnum)]
enum Backend {
    Biodynamo,
    Rust,
}

#[derive(Subcommand)]
enum Action {
    /// Check schema, units, references and adapter capabilities.
    Validate { model: PathBuf },
    /// Generate an editable BioDynaMo project into a new directory.
    Generate {
        model: PathBuf,
        output: PathBuf,
        #[arg(long, default_value = "normal")]
        condition: String,
    },
    /// Build a model in a new run directory for later execution.
    Build {
        model: PathBuf,
        output: PathBuf,
        #[arg(long, default_value = "normal")]
        condition: String,
        /// Use a sourced local BioDynaMo v1.04 installation.
        #[arg(long)]
        native: bool,
    },
    /// Prepare, build and execute a model in a new run directory.
    Run {
        model: PathBuf,
        output: PathBuf,
        #[arg(long)]
        condition: Option<String>,
        #[arg(long, value_enum, default_value = "biodynamo")]
        backend: Backend,
        /// Use a sourced local BioDynaMo v1.04 installation.
        #[arg(long)]
        native: bool,
    },
    /// Execute a run created by the build command.
    Start { run: PathBuf },
    /// Stop an active build, simulation, or result conversion.
    Stop { run: PathBuf },
    /// Print the saved run record and optionally its most recent logs.
    Inspect {
        run: PathBuf,
        #[arg(long)]
        logs: bool,
    },
}

fn main() -> Result<()> {
    let interrupt = Arc::new(AtomicBool::new(false));
    let handler = interrupt.clone();
    ctrlc::set_handler(move || handler.store(true, Ordering::Relaxed))?;
    match Cli::parse().command {
        Action::Validate { model } => {
            let model = validate(Model::parse(&Sources::read(&model)?)?)?;
            println!(
                "Valid model with {} populations and {} conditions.",
                model.cells.populations.len(),
                model.experiment.conditions.len()
            );
        }
        Action::Generate {
            model,
            output,
            condition,
        } => {
            generate(
                &validate(Model::parse(&Sources::read(&model)?)?)?,
                &condition,
                &output,
            )?;
        }
        Action::Build {
            model,
            output,
            condition,
            native,
        } => {
            prepare(model, output, &condition, biodynamo(native))?.build(&interrupt)?;
        }
        Action::Run {
            model,
            output,
            condition,
            backend,
            native,
        } => {
            let (engine, default_condition) = match backend {
                Backend::Biodynamo => (biodynamo(native), "normal"),
                Backend::Rust => {
                    ensure!(!native, "--native selects a local BioDynaMo installation");
                    (Engine::Rust, "standard")
                }
            };
            let run = prepare(
                model,
                output,
                condition.as_deref().unwrap_or(default_condition),
                engine,
            )?;
            run.build(&interrupt)?;
            run.execute_built(&interrupt)?;
            println!("Results saved to {}", run.path().join("results").display());
        }
        Action::Start { run } => Run::open(&run)?.execute_built(&interrupt)?,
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

fn biodynamo(native: bool) -> Engine {
    if native {
        Engine::Native
    } else {
        Engine::Container
    }
}

fn prepare(model: PathBuf, output: PathBuf, condition: &str, engine: Engine) -> Result<Run> {
    let run = Run::prepare(&output, &Sources::read(&model)?, condition, engine)?;
    eprintln!("Run directory: {}", run.path().display());
    Ok(run)
}
