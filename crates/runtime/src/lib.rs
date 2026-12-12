//! Persistent run supervision shared by the CLI and Studio.

// Keep format selection upstream of simulation and run archiving.
mod authored;
mod batch;
mod execution;
mod input;
mod measurements;
mod playback;
mod provenance;
mod results;
mod simulation;
mod vtk;

/// Bounded independent execution and its saved report.
pub use batch::{BatchEntry, BatchSummary, run_batch};
pub use execution::{AllWorkers, Execution, ExecutionMode, WorkerRequest};
/// Source diagnostics with the original model document for annotated reports.
pub use input::SomaSourceError;
/// Runtime source boundary for standalone Soma and project archives.
pub use input::{ModelInput, PlacementPreview};
pub use playback::PlaybackAssets;
pub use results::{Frame, Results};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use somasim_core::SphericalMechanics;
use somasim_model::{Model, SphericalCoefficients};

use somasim_validator::{ValidatedModel, validate};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const STOP_FILE: &str = ".stop";
const ENGINE: &str = "rust";

/// Validate engine-independent values, then apply the runtime's initial cell budget.
///
/// # Parameters
/// - `model`: A decoded model whose references and numerical ranges still need checking.
///
/// # Returns
/// Validated engine inputs independent of the source container.
///
/// # Errors
/// Reports model validation failures or an initial population beyond the cell budget.
fn validate_model(model: Model) -> Result<ValidatedModel> {
    let model = validate(model)?;
    let count: u64 = model
        .cells
        .populations
        .iter()
        .map(|p| u64::from(p.count))
        .sum();
    let limit = somasim_core::MAX_CELLS;
    ensure!(
        count <= limit as u64,
        "SomaSim supports at most {limit} live cells"
    );
    Ok(model)
}

/// The status in run.json is atomically replaced at each phase transition.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Prepared,
    // Historical statuses retained for archived run records.
    Building,
    Built,
    Converting,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// Persistent run metadata. Output paths are relative to the run directory.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Record {
    pub version: u32,
    /// Latest published phase or terminal outcome of this run.
    pub status: Status,
    /// Diagnostic chain for a failed run, including diagnostic identifiers and source locations when available.
    pub error: Option<String>,
    pub condition: String,
    pub engine: String,
    pub expected_engine_version: String,
    pub engine_version: Option<String>,
    pub seed: u32,
    /// Effective thread count. Retained for historical readers of the run record.
    pub threads: u32,
    /// Worker budgets and mode. Historical saved results may omit these settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<Execution>,
    pub steps: u32,
    pub snapshot_interval: u32,
    pub time_step_min: f64,
    /// Effective force settings and numerical policy for runs using spherical mechanics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spherical_mechanics: Option<RecordedSphericalMechanics>,
    /// Snapshot relaxation is a separate geometric solver from ordered contact.
    #[serde(default)]
    pub snapshot_contacts: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub field: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    pub populations: Vec<String>,
    /// Source language version for Soma archives. Legacy YAML records omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language_version: Option<u32>,
    pub inputs: String,
    pub native: String,
    pub logs: String,
    pub results: String,
}

/// Reproducibility metadata for the spherical force phase. The run record
/// already supplies the timestep, seed, and engine version.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RecordedSphericalMechanics {
    /// Version of the solver and its numerical policy.
    pub solver: String,
    /// Versioned source of the experiment's default coefficients.
    pub preset: String,
    /// Effective coefficients after applying authored overrides.
    pub coefficients: SphericalCoefficients,
    /// Strict net force threshold in model force units.
    pub adherence: f64,
    /// Maximum mechanical displacement per step in µm.
    pub max_displacement_um: f64,
    /// Separation below which the solver draws a fallback force, in µm.
    pub coincident_distance_um: f64,
    /// Absolute bound of each component of the fallback force.
    pub coincident_force: f64,
    /// Fixed model mass per µm³.
    pub mass_density: f64,
}

impl RecordedSphericalMechanics {
    /// Capture the effective settings and numerical policy of a validated experiment.
    ///
    /// # Parameters
    /// - `model`: Validated experiment with resolved preset and overrides.
    ///
    /// # Returns
    /// Metadata for spherical mechanics, or `None` for positional relaxation.
    fn from_model(model: &ValidatedModel) -> Option<Self> {
        // The validator resolves coefficients only for the configured force solver.
        let (preset, coefficients) = model.spherical_coefficients()?;
        // Read the integration settings belonging to the same experiment.
        let settings = model.experiment.spherical_mechanics.as_ref()?;
        // Keep the complete force configuration alongside the archived source.
        Some(Self {
            solver: SphericalMechanics::SOLVER_VERSION.into(),
            preset: preset.into(),
            coefficients,
            adherence: settings.adherence,
            max_displacement_um: settings.max_displacement_um,
            coincident_distance_um: SphericalMechanics::COINCIDENT_DISTANCE_UM,
            coincident_force: SphericalMechanics::COINCIDENT_FORCE,
            mass_density: SphericalMechanics::MASS_DENSITY,
        })
    }
}

/// Entry-point overrides kept separate from the exact archived source.
#[derive(Clone, Copy, Debug, Default)]
pub struct RunOptions {
    /// Override the model's positive seed, when supplied.
    pub seed: Option<u32>,
    /// Override the requested number of CPU workers, when supplied.
    pub threads: Option<WorkerRequest>,
}

/// A directory containing the original model, run state, and results.
#[derive(Clone, Debug)]
pub struct Run {
    root: PathBuf,
}

impl Run {
    /// Prepare a run from the captured source and persist its exact authored bytes.
    ///
    /// # Parameters
    /// - `path`: New run directory with an existing parent.
    /// - `input`: Captured Soma source from a file, archive, or editor.
    /// - `condition`: Optional condition name. Omission selects the first declared one.
    ///
    /// # Returns
    /// A prepared run available through the standard execute and inspect methods.
    ///
    /// # Errors
    /// Returns validation or archive errors. Invalid source does not create a run directory.
    pub fn prepare_input(path: &Path, input: &ModelInput, condition: Option<&str>) -> Result<Self> {
        Self::prepare_with(path, input, condition, RunOptions::default())
    }

    /// Prepare a run with an entry-point override recorded beside its authored inputs.
    ///
    /// # Parameters
    /// - `path`: New run directory with an existing parent.
    /// - `input`: Original source to retain for replay and diagnostics.
    /// - `condition`: Optional condition name in that source.
    /// - `options`: Explicit seed and worker overrides.
    ///
    /// # Returns
    /// A prepared run with an effective execution budget in its record.
    ///
    /// # Errors
    /// Reports validation, condition, worker range, or archive errors.
    pub fn prepare_with(
        path: &Path,
        input: &ModelInput,
        condition: Option<&str>,
        options: RunOptions,
    ) -> Result<Self> {
        let model = input.validate()?;
        let seed = options.seed.unwrap_or(model.experiment.seed);
        ensure!(seed > 0, "experiment.seed: expected a positive seed");
        let execution = Execution::resolve(WorkerRequest::selected(
            options.threads,
            model.experiment.threads,
        ))?;
        let conditions = &model.experiment.conditions;
        let condition = condition.unwrap_or(&conditions[0].id);
        ensure!(
            conditions.iter().any(|item| item.id == condition),
            "unknown experiment condition {condition}"
        );
        fs::create_dir(path).with_context(|| format!("creating run {}", path.display()))?;
        let run = Self {
            root: path.canonicalize()?,
        };
        let record = Record {
            version: 1,
            status: Status::Prepared,
            error: None,
            condition: condition.into(),
            engine: ENGINE.into(),
            expected_engine_version: somasim_core::VERSION.into(),
            engine_version: None,
            seed,
            threads: execution.effective_threads,
            execution: Some(execution),
            steps: model.experiment.steps,
            snapshot_interval: model.experiment.snapshot_interval,
            time_step_min: model.experiment.time_step_min,
            spherical_mechanics: RecordedSphericalMechanics::from_model(&model),
            snapshot_contacts: model.experiment.snapshot_contacts,
            field: model
                .environment
                .field
                .as_ref()
                .map(|field| field.name.clone())
                .unwrap_or_default(),
            fields: model
                .environment
                .fields
                .as_ref()
                .map(|fields| fields.iter().map(|field| field.name.clone()).collect())
                .unwrap_or_default(),
            populations: authored::population_names(&model),
            language_version: Some(somasim_language::LANGUAGE_VERSION),
            inputs: "inputs".into(),
            native: "vtk".into(),
            logs: "run.log".into(),
            results: "results".into(),
        };
        let prepare_files = || -> Result<()> {
            let inputs = run.root.join("inputs");
            // Reserve the source location before writing the captured model.
            fs::create_dir(&inputs).context("creating run inputs")?;
            // Capture the source independently of its original file or archive path.
            fs::write(inputs.join(input::SOMA_SOURCE_FILE), &input.source)
                .context("archiving model.soma")?;
            // Create the progress log before anyone can observe the prepared status.
            File::create(run.root.join("run.log")).context("creating run log")?;
            Ok(())
        };
        // A reserved directory remains inspectable even when archiving fails.
        if let Err(error) = prepare_files() {
            let mut record = record;
            return Err(run.fail(&mut record, error));
        } else {
            run.save(&record)?;
        }
        Ok(run)
    }

    /// Open an existing recorded directory and check that its metadata can be read. Use it to
    /// inspect or stop a run by path, including archived runs whose original engine is
    /// unavailable.
    pub fn open(path: &Path) -> Result<Self> {
        let run = Self {
            root: path
                .canonicalize()
                .with_context(|| format!("opening {}", path.display()))?,
        };
        run.record()?;
        Ok(run)
    }

    /// Borrow the canonical run directory. Pass this location to callers that need to poll or
    /// reopen the same record even if their working directory changes.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// Read the current persisted run metadata. Poll through this method rather than retaining
    /// an earlier record because the supervising process replaces the file as status changes.
    pub fn record(&self) -> Result<Record> {
        read_json(&self.root.join("run.json"))
    }

    /// Resolve the export directory after successful completion. The location is selected from
    /// known engine layouts so archived results stay usable without trusting arbitrary paths
    /// from their metadata.
    pub fn exports(&self) -> Result<PathBuf> {
        let record = self.record()?;
        ensure!(
            record.status == Status::Succeeded,
            "run exports are available after completion"
        );
        let relative = match record.engine.as_str() {
            ENGINE => "vtk",
            "container" | "native" => "project/native/somasim-engine",
            other => anyhow::bail!("unknown archived engine {other}"),
        };
        Ok(self.root.join(relative))
    }

    /// Read the timing artifact after execution. Older runs may lack it.
    ///
    /// # Parameters
    /// - `self`: Open run to inspect.
    ///
    /// # Returns
    /// The original JSON text, or `None` if no report was written.
    ///
    /// # Errors
    /// Returns an error if the report cannot be read for a reason other than absence.
    pub fn timing_report(&self) -> Result<Option<String>> {
        // Use the same fixed artifact name as the shared executor.
        match fs::read_to_string(self.root.join("timing.json")) {
            // Preserve the original JSON for display and copying.
            Ok(report) => Ok(Some(report)),
            // Allow inspection of archived runs without timing data.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            // Keep other I/O errors visible to the caller.
            Err(error) => Err(error).context("reading timing.json"),
        }
    }

    /// Read up to 64 KiB of progress output. Decode lossily because the bounded read can
    /// start within a UTF-8 character. Failed preparation and archived runs may lack a log.
    ///
    /// # Parameters
    /// - `self`: Run whose progress log should be read.
    ///
    /// # Returns
    /// The log tail, or an empty string when no log file is available.
    ///
    /// # Errors
    /// Returns I/O errors other than absence of the log.
    pub fn logs(&self) -> Result<String> {
        use std::io::Read;
        // Allow inspection to show terminal metadata even when no worker log was created.
        let mut file = match File::open(self.root.join("run.log")) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(String::new());
            }
            Err(error) => return Err(error).context("opening run.log"),
        };
        // Bound work for callers polling during long simulations.
        let offset = file.metadata()?.len().saturating_sub(65_536);
        // Seek before reading so early progress is never loaded into memory.
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        // The worker may append after the seek, so bound the read separately.
        file.take(65_536).read_to_end(&mut bytes)?;
        // The tail can start between UTF-8 code units.
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Execute a prepared Rust run while holding an exclusive lock. Read the archived inputs,
    /// publish the running state before setup, and persist the worker's final outcome.
    ///
    /// # Parameters
    /// - `self`: Prepared run that owns the archived model and output directory.
    /// - `interrupt`: Entry point's cooperative cancellation flag, polled during execution.
    ///
    /// # Returns
    /// Success once the scientific outputs and succeeded record are both published.
    ///
    /// # Errors
    /// Returns a supervision error if the run cannot be started. Once running, returns the
    /// worker's failure or cancellation after attempting to publish the terminal record.
    pub fn execute(&self, interrupt: &AtomicBool) -> Result<()> {
        let archived = self.record()?;
        ensure!(archived.engine == ENGINE, "archived runs are read-only");
        ensure!(
            archived.language_version.is_some(),
            "this historical run is read-only. Start new runs with a .soma or .somaproj model"
        );
        let _lock = self.lock()?;
        // Re-read under the lock so a stale Prepared record cannot start a second worker.
        let mut record = self.record()?;
        ensure!(
            record.status == Status::Prepared,
            "expected a prepared run, got {:?}",
            record.status
        );
        record.engine_version = Some(somasim_core::VERSION.into());
        self.transition(&mut record, Status::Running)?;
        let work = (|| {
            // The record selects the archived version, and only the copied source is read.
            let version = record
                .language_version
                .context("missing archived Soma version")?;
            ensure!(
                version == somasim_language::LANGUAGE_VERSION,
                "unsupported archived Soma language version {version}"
            );
            let source = self.root.join("inputs").join(input::SOMA_SOURCE_FILE);
            let model = ModelInput::read_soma(&source)?.validate()?;
            // Reject a mismatch before executing a prepared run with different force settings.
            ensure!(
                record.snapshot_contacts == model.experiment.snapshot_contacts,
                "archived contact solver differs from the prepared run"
            );
            let mechanics = RecordedSphericalMechanics::from_model(&model);
            ensure!(
                record.spherical_mechanics.is_none() || record.spherical_mechanics == mechanics,
                "archived spherical mechanics settings differ from the prepared run"
            );
            // Older prepared runs may lack resolved settings. Publish them before stepping.
            record.spherical_mechanics = mechanics;
            // A prepared run may have moved to a host with a different CPU allocation.
            let execution = Execution::resolve(record.execution.map_or(
                WorkerRequest::Count(record.threads),
                |value| {
                    if value.automatic {
                        WorkerRequest::All(AllWorkers::All)
                    } else {
                        WorkerRequest::Count(value.requested_threads)
                    }
                },
            ))?;
            record.execution = Some(execution);
            record.threads = execution.effective_threads;
            self.save(&record)?;
            simulation::run(&self.root, &record, &model, execution, || {
                self.cancelled(interrupt)
            })
        })();
        // Publish the worker's outcome rather than sampling the stop request a second time.
        self.finish(&mut record, work)
    }

    /// Signal a running Rust simulation by creating its stop marker. The executing process
    /// observes the request at a cancellation check and publishes the terminal status.
    pub fn stop(&self) -> Result<()> {
        let record = self.record()?;
        ensure!(
            record.engine == ENGINE && record.status == Status::Running,
            "run is not active"
        );
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join(STOP_FILE))?;
        Ok(())
    }

    /// Read the finalized snapshot index after a successful run. Use this for timeline
    /// navigation and population summaries. Verify the index's format before reading frames.
    ///
    /// # Parameters
    /// - `self`: Run whose completed results should be reopened.
    ///
    /// # Returns
    /// The population labels and ordered timeline.
    ///
    /// # Errors
    /// Returns an error if the run is incomplete or the index is unreadable or incompatible.
    pub fn results(&self) -> Result<Results> {
        // Failed and cancelled runs can contain partial exports.
        ensure!(
            self.record()?.status == Status::Succeeded,
            "results are available after a successful run"
        );
        // Both Studio playback and the headless reader use the same format check.
        Results::read(&self.root.join("results/index.json"))
    }

    /// Read the frame for an exact saved step. Verify membership in the index first so only
    /// published snapshots are available to playback.
    pub fn frame(&self, step: u32) -> Result<Frame> {
        let results = self.results()?;
        let sample = results.snapshot(step)?;
        let frame: Frame = read_json(&self.root.join(format!("results/{step}.json")))?;
        // A valid JSON file can still belong to a different step or run.
        let (counts, arrested) = frame.population_counts(results.populations.len())?;
        ensure!(
            frame.step == step
                && frame.time_min == sample.time_min
                && counts == sample.counts
                && arrested == sample.arrested,
            "frame does not match the saved index at step {step}"
        );
        Ok(frame)
    }

    /// Set the in-memory record status and publish it through the atomic metadata writer. Call
    /// this at lifecycle boundaries so pollers observe a complete record.
    fn transition(&self, record: &mut Record, status: Status) -> Result<()> {
        record.status = status;
        self.save(record)
    }

    /// Publish the terminal status from the worker's result. The worker reports cancellation
    /// only when it observes a request at a safe boundary.
    ///
    /// # Parameters
    /// - `self`: Run whose metadata will be updated.
    /// - `record`: Current run metadata to publish with the outcome.
    /// - `result`: Worker result containing success, observed cancellation, or a failure.
    ///
    /// # Returns
    /// Success after a completed run is published.
    ///
    /// # Errors
    /// Returns cancellation, the original execution failure, or a record publishing error.
    fn finish(&self, record: &mut Record, result: Result<()>) -> Result<()> {
        match result {
            // A late stop cannot invalidate results already completed by the worker.
            Ok(()) => self.transition(record, Status::Succeeded),
            // Cooperative cancellation is visible in the status and leaves the failure field empty.
            Err(error) if error.is::<simulation::Cancelled>() => {
                self.transition(record, Status::Cancelled)?;
                Err(error)
            }
            // Keep the diagnostic even when a separate cancellation request is pending.
            Err(error) => Err(self.fail(record, error)),
        }
    }

    /// Record a failure so a later process can inspect it while the current caller retains
    /// the original error type and context.
    ///
    /// # Parameters
    /// - `self`: Run whose terminal failure will be published.
    /// - `record`: Metadata to update with the diagnostic and failed status.
    /// - `error`: Original preparation or execution failure.
    ///
    /// # Returns
    /// The original failure with additional context if the record could not be written.
    fn fail(&self, record: &mut Record, error: anyhow::Error) -> anyhow::Error {
        // Write the full diagnostic chain together with the terminal status.
        record.error = Some(format!("{error:#}"));
        match self.transition(record, Status::Failed) {
            Ok(()) => error,
            // Preserve the original as a cause in case both writes failed.
            Err(publish) => error.context(format!("publishing failed run record: {publish:#}")),
        }
    }

    /// Serialize metadata into a temporary file in the run directory before replacing the
    /// public record. The same-directory replacement lets readers poll without seeing partial
    /// JSON.
    fn save(&self, record: &Record) -> Result<()> {
        let mut staged = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer_pretty(&mut staged, record)?;
        staged.write_all(b"\n")?;
        // Publish only after serialization succeeds so polling readers see valid JSON.
        staged.persist(self.root.join("run.json"))?;
        Ok(())
    }

    /// Acquire the run’s process-level lock without waiting. Keep the returned file alive for
    /// the entire execution so a second supervisor cannot write the same results concurrently.
    fn lock(&self) -> Result<File> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(".lock"))?;
        file.try_lock()
            .context("run is already supervised by another process")?;
        Ok(file)
    }

    /// Poll both the entry point’s interrupt flag and the run directory’s stop marker. This
    /// combines in-process cancellation with requests from another CLI or Studio process.
    fn cancelled(&self, interrupt: &AtomicBool) -> bool {
        interrupt.load(Ordering::Relaxed) || self.root.join(STOP_FILE).exists()
    }
}

/// Decode persisted JSON through a buffered reader. Report the path on open or decode failure
/// so callers can distinguish unreadable records from malformed results.
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("reading {}", path.display()))
}
