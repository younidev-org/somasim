//! Run independent worlds on one shared worker budget. Individual runs keep the
//! reference scheduler so nested pools cannot exceed the batch allocation.

use crate::{Execution, ModelInput, Run, RunOptions, Status, WorkerRequest};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde::Serialize;
use std::{collections::HashSet, fs, path::Path, sync::atomic::AtomicBool};

/// Outcome of one requested condition and seed, in deterministic plan order.
#[derive(Serialize)]
pub struct BatchEntry {
    /// Path relative to the batch output directory.
    pub directory: String,
    /// Authored condition name.
    pub condition: String,
    /// Effective seed of this independent world.
    pub seed: u32,
    /// Persisted run state, or failed if preparation did not publish a record.
    pub status: Status,
    /// Failure or cancellation detail when execution did not succeed.
    pub error: Option<String>,
}

/// CPU settings and outcomes published once every batch job has returned.
#[derive(Serialize)]
pub struct BatchSummary {
    /// Requested and effective budget shared across otherwise sequential runs.
    pub execution: Execution,
    /// Condition-major, seed-minor results independent of worker completion order.
    pub runs: Vec<BatchEntry>,
}

/// Run the product of selected conditions and seeds into a fresh output directory.
///
/// # Parameters
/// - `root`: New batch directory with an existing parent.
/// - `input`: Model source to archive independently for every job.
/// - `conditions`: Selected condition names, or all authored conditions when empty.
/// - `seeds`: Positive seeds, or the authored seed when empty.
/// - `threads`: Requested budget, falling back to the authored thread count.
/// - `interrupt`: Shared cancellation flag checked by each run supervisor.
///
/// # Returns
/// Results in plan order, also saved as batch.json. A job failure does not hide other outcomes.
///
/// # Errors
/// Rejects invalid selections or an unavailable destination or worker pool.
pub fn run_batch(
    root: &Path,
    input: &ModelInput,
    conditions: &[String],
    seeds: &[u32],
    threads: Option<WorkerRequest>,
    interrupt: &AtomicBool,
) -> Result<BatchSummary> {
    let model = input.validate()?;
    let all_conditions = model
        .experiment
        .conditions
        .iter()
        .map(|value| value.id.clone())
        .collect::<Vec<_>>();
    let conditions = if conditions.is_empty() {
        &all_conditions
    } else {
        conditions
    };
    ensure!(
        conditions
            .iter()
            .all(|condition| all_conditions.contains(condition)),
        "batch contains an unknown condition"
    );
    ensure!(
        conditions.iter().collect::<HashSet<_>>().len() == conditions.len(),
        "batch conditions must be unique"
    );
    let default_seed = [model.experiment.seed];
    let seeds = if seeds.is_empty() {
        &default_seed
    } else {
        seeds
    };
    ensure!(
        seeds.iter().all(|&seed| seed > 0),
        "batch seeds must be positive"
    );
    ensure!(
        seeds.iter().collect::<HashSet<_>>().len() == seeds.len(),
        "batch seeds must be unique"
    );
    let execution = Execution::resolve(WorkerRequest::selected(threads, model.experiment.threads))?;
    let pool = execution.pool()?;
    fs::create_dir(root).with_context(|| format!("creating batch directory {}", root.display()))?;

    // A fixed plan gives distinct directories and a stable report even when jobs complete out of order.
    let jobs: Vec<_> = conditions
        .iter()
        .flat_map(|condition| seeds.iter().map(move |&seed| (condition, seed)))
        .collect();
    let execute = |&(condition, seed): &(&String, u32)| {
        let directory = format!("{condition}-{seed}");
        let path = root.join(&directory);
        let result = Run::prepare_with(
            &path,
            input,
            Some(condition),
            RunOptions {
                seed: Some(seed),
                threads: Some(WorkerRequest::Count(1)),
            },
        )
        .and_then(|run| run.execute(interrupt));
        let status = Run::open(&path)
            .and_then(|run| run.record())
            .map_or(Status::Failed, |record| record.status);
        BatchEntry {
            directory,
            condition: condition.clone(),
            seed,
            status,
            error: result.err().map(|error| format!("{error:#}")),
        }
    };
    let runs = if let Some(pool) = pool {
        pool.install(|| jobs.par_iter().map(execute).collect())
    } else {
        jobs.iter().map(execute).collect()
    };
    let summary = BatchSummary { execution, runs };
    let mut manifest = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer_pretty(&mut manifest, &summary)?;
    manifest
        .persist(root.join("batch.json"))
        .context("publishing batch results")?;
    Ok(summary)
}
