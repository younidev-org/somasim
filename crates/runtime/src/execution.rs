//! Resolve a per-run or per-batch CPU budget without configuring Rayon's global pool.

use anyhow::{Context, Result};
use rayon::{ThreadPool, ThreadPoolBuilder};
use serde::{Deserialize, Serialize};

/// Explicit worker selection from a CLI or desktop control.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case", untagged)]
pub enum WorkerRequest {
    /// Use every logical CPU available to this process.
    All(AllWorkers),
    /// Limit the pool to this many workers before applying the host allocation.
    Count(u32),
}

/// Serialized spelling for the automatic worker selection.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AllWorkers {
    /// Select all available CPUs.
    All,
}

impl WorkerRequest {
    /// Resolve an explicit override before considering the model's optional cap.
    ///
    /// # Parameters
    /// - `override_request`: Optional entry-point selection.
    /// - `authored`: Cap from the model, or absence for the automatic policy.
    ///
    /// # Returns
    /// The selected policy before reading host availability.
    pub(crate) fn selected(override_request: Option<Self>, authored: Option<u32>) -> Self {
        override_request.unwrap_or_else(|| authored.map_or(Self::All(AllWorkers::All), Self::Count))
    }
}

impl std::str::FromStr for WorkerRequest {
    type Err = std::num::ParseIntError;

    /// Accept the CLI's automatic spelling or a base-ten worker count.
    ///
    /// # Parameters
    /// - `value`: User-supplied `--threads` value.
    ///
    /// # Returns
    /// A policy ready for shared budget validation.
    ///
    /// # Errors
    /// Reports a text value other than `all` or a valid unsigned integer.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.eq_ignore_ascii_case("all") {
            Ok(Self::All(AllWorkers::All))
        } else {
            value.parse().map(Self::Count)
        }
    }
}

/// Worker mode selected for a run. Small kernels may still execute inline.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    /// Reference scheduler with no worker pool.
    Sequential,
    /// Ordered scheduler with selected numerical kernels on a bounded pool.
    Rayon,
}

/// Recorded requested and effective worker budgets.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Execution {
    /// Number requested by the model or entry point.
    pub requested_threads: u32,
    /// Automatic budgets are recalculated if a prepared run moves to another host.
    #[serde(default)]
    pub automatic: bool,
    /// Maximum active workers after considering the process CPU allocation.
    pub effective_threads: u32,
    /// Mode selected by the effective count.
    pub mode: ExecutionMode,
}

impl Execution {
    /// Validate the requested count and resolve it against the current host allocation.
    ///
    /// # Parameters
    /// - `request`: Automatic or explicit worker selection.
    ///
    /// # Returns
    /// Execution settings usable by both a single run and a batch.
    ///
    /// # Errors
    /// Rejects a worker count outside the supported authoring range.
    pub(crate) fn resolve(request: WorkerRequest) -> Result<Self> {
        let available = std::thread::available_parallelism().map_or(1, |threads| {
            u32::try_from(threads.get()).unwrap_or(u32::MAX)
        });
        // Only explicit counts are capped by the model's supported input range.
        let automatic = matches!(request, WorkerRequest::All(_));
        let requested_threads = match request {
            WorkerRequest::All(_) => available,
            WorkerRequest::Count(threads) => {
                somasim_validator::validate_threads(threads)?;
                threads
            }
        };
        let effective_threads = available.min(requested_threads);
        let mode = if effective_threads == 1 {
            ExecutionMode::Sequential
        } else {
            ExecutionMode::Rayon
        };
        Ok(Self {
            requested_threads,
            automatic,
            effective_threads,
            mode,
        })
    }

    /// Allocate a private pool only for a selected multicore run.
    ///
    /// # Parameters
    /// - `self`: Effective execution budget for this host.
    ///
    /// # Returns
    /// A pool sized to the effective count, or none for reference execution.
    ///
    /// # Errors
    /// Reports any failure to allocate the worker pool.
    pub(crate) fn pool(self) -> Result<Option<ThreadPool>> {
        if self.mode == ExecutionMode::Sequential {
            return Ok(None);
        }
        ThreadPoolBuilder::new()
            .num_threads(self.effective_threads as usize)
            .build()
            .map(Some)
            .context("creating the bounded CPU worker pool")
    }
}
