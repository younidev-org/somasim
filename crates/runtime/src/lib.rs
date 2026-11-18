//! Persistent run supervision shared by the CLI and Studio.

// Keep format selection upstream of simulation and run archiving.
mod input;
mod results;
mod simulation;
mod vtk;

/// Runtime source boundary for standalone Soma or YAML directories.
pub use input::ModelInput;
/// Numerical validation error with enough source context for annotated reports.
pub use input::SomaSourceError;
pub use results::{Frame, Results};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use somasim_core::SphericalMechanics;
use somasim_model::{Model, Sources, SphericalCoefficients};
use somasim_validator::{ValidatedModel, validate};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const STOP_FILE: &str = ".stop";
const ENGINE: &str = "rust";

/// Use this entry point when checking editor or CLI input before execution. It adds the
/// engine’s live-cell budget to schema and numerical validation so oversized initial
/// populations fail before a run directory is created.
pub fn validate_sources(sources: &Sources) -> Result<ValidatedModel> {
    // Decode the original YAML through the shared model before checking world limits.
    validate_model(Model::parse(sources)?)
}

/// Validate engine-independent values, then apply the runtime's initial cell budget.
///
/// # Parameters
/// - `model`: A decoded model whose references and numerical ranges still need checking.
///
/// # Returns
/// The validated inputs that both source formats pass to the engine.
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
    pub status: Status,
    pub error: Option<String>,
    pub condition: String,
    pub engine: String,
    pub expected_engine_version: String,
    pub engine_version: Option<String>,
    pub seed: u32,
    pub threads: u32,
    pub steps: u32,
    pub snapshot_interval: u32,
    pub time_step_min: f64,
    /// Effective force settings and numerical policy for runs using spherical mechanics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spherical_mechanics: Option<RecordedSphericalMechanics>,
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

/// A directory containing the original model, run state, and results.
#[derive(Clone, Debug)]
pub struct Run {
    root: PathBuf,
}

impl Run {
    /// Prepare a new directory from the exact supplied source text. Omit the condition to
    /// select the first declaration. The copied inputs make the run independent of subsequent
    /// edits, and an existing destination is rejected to protect prior results.
    pub fn prepare(path: &Path, sources: &Sources, condition: Option<&str>) -> Result<Self> {
        // Keep the editor and existing Rust callers on their original archive format.
        Self::prepare_model(
            path,
            validate_sources(sources)?,
            condition,
            None,
            |inputs| {
                for (name, content) in [
                    ("environment.yaml", &sources.environment),
                    ("cells.yaml", &sources.cells),
                    ("experiment.yaml", &sources.experiment),
                ] {
                    fs::write(inputs.join(name), content)?;
                }
                Ok(())
            },
        )
    }

    /// Prepare a run from the captured source and persist its exact authored bytes.
    ///
    /// # Parameters
    /// - `path`: New run directory with an existing parent.
    /// - `input`: Standalone Soma or legacy YAML source input.
    /// - `condition`: Optional condition name. Omission selects the first declared one.
    ///
    /// # Returns
    /// A prepared run available through the standard execute and inspect methods.
    ///
    /// # Errors
    /// Returns validation or archive errors. Invalid source does not create a run directory.
    pub fn prepare_input(path: &Path, input: &ModelInput, condition: Option<&str>) -> Result<Self> {
        match input {
            ModelInput::Yaml(sources) => Self::prepare(path, sources, condition),
            ModelInput::Soma { source, .. } => Self::prepare_model(
                path,
                input.validate()?,
                condition,
                Some(somasim_language::LANGUAGE_VERSION),
                |inputs| {
                    // Archive under a fixed name to keep replay independent of source paths.
                    fs::write(inputs.join(input::SOMA_SOURCE_FILE), source)?;
                    Ok(())
                },
            ),
        }
    }

    /// Create the shared run record and populate its input archive after validation.
    ///
    /// # Parameters
    /// - `path`: New directory to own the run.
    /// - `model`: Validated settings consumed by the run record.
    /// - `condition`: Optional condition name.
    /// - `language_version`: Soma version, or `None` for a YAML archive.
    /// - `archive`: Writer for the exact authored source within the new input directory.
    ///
    /// # Returns
    /// A prepared run, after the input archive is published.
    ///
    /// # Errors
    /// Reports unknown conditions and I/O failures. Archive failures are recorded as failed runs.
    fn prepare_model(
        path: &Path,
        model: ValidatedModel,
        condition: Option<&str>,
        language_version: Option<u32>,
        archive: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<Self> {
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
            seed: model.experiment.seed,
            threads: model.experiment.threads,
            steps: model.experiment.steps,
            snapshot_interval: model.experiment.snapshot_interval,
            time_step_min: model.experiment.time_step_min,
            spherical_mechanics: RecordedSphericalMechanics::from_model(&model),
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
            populations: model
                .cells
                .populations
                .iter()
                .map(|population| population.id.clone())
                .collect(),
            language_version,
            inputs: "inputs".into(),
            native: "vtk".into(),
            logs: "run.log".into(),
            results: "results".into(),
        };
        let prepare_files = || -> Result<()> {
            let inputs = run.root.join("inputs");
            fs::create_dir(&inputs)?;
            // Defer format-specific writes until the destination is reserved.
            archive(&inputs)?;
            File::create(run.root.join("run.log"))?;
            Ok(())
        };
        if let Err(error) = prepare_files() {
            let mut record = record;
            record.error = Some(format!("{error:#}"));
            run.transition(&mut record, Status::Failed)?;
            return Err(error);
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

    /// Read up to 64 KiB from the end of the log for progress display. Decode lossily because
    /// the bounded read can start within a UTF-8 character.
    pub fn logs(&self) -> Result<String> {
        use std::io::Read;
        let mut file = File::open(self.root.join("run.log"))?;
        let offset = file.metadata()?.len().saturating_sub(65_536);
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take(65_536).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Execute a prepared Rust run while holding an exclusive lock. Read the archived inputs,
    /// publish Running before simulation, and persist the final outcome. Pass a shared atomic
    /// flag for cooperative interruption from the entry point.
    pub fn execute(&self, interrupt: &AtomicBool) -> Result<()> {
        ensure!(
            self.record()?.engine == ENGINE,
            "archived runs are read-only"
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
            // The record selects the archived format and version, never the original path.
            let inputs = self.root.join("inputs");
            let model = match record.language_version {
                None => validate_sources(&Sources::read(&inputs)?)?,
                Some(version) => {
                    ensure!(
                        version == somasim_language::LANGUAGE_VERSION,
                        "unsupported archived Soma language version {version}"
                    );
                    ModelInput::read_soma(&inputs.join(input::SOMA_SOURCE_FILE))?.validate()?
                }
            };
            // Reject a mismatch before executing a prepared run with different force settings.
            let mechanics = RecordedSphericalMechanics::from_model(&model);
            ensure!(
                record.spherical_mechanics.is_none() || record.spherical_mechanics == mechanics,
                "archived spherical mechanics settings differ from the prepared run"
            );
            // Older prepared runs may lack resolved settings. Publish them before stepping.
            if record.spherical_mechanics != mechanics {
                record.spherical_mechanics = mechanics;
                self.save(&record)?;
            }
            simulation::run(&self.root, &record, &model, || self.cancelled(interrupt))
        })();
        self.finish(&mut record, work, interrupt)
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
    /// navigation and population summaries rather than scanning potentially partial frame
    /// files.
    pub fn results(&self) -> Result<Results> {
        ensure!(
            self.record()?.status == Status::Succeeded,
            "results are available after a successful run"
        );
        read_json(&self.root.join("results/index.json"))
    }

    /// Read the frame for an exact saved step. Verify membership in the index first so only
    /// published snapshots are available to playback.
    pub fn frame(&self, step: u32) -> Result<Frame> {
        ensure!(
            self.results()?
                .snapshots
                .iter()
                .any(|entry| entry.step == step),
            "unknown snapshot step {step}"
        );
        read_json(&self.root.join(format!("results/{step}.json")))
    }

    /// Set the in-memory record status and publish it through the atomic metadata writer. Call
    /// this at lifecycle boundaries so pollers observe a complete record.
    fn transition(&self, record: &mut Record, status: Status) -> Result<()> {
        record.status = status;
        self.save(record)
    }

    /// Resolve the worker outcome into a terminal status. An observed stop takes precedence
    /// over a worker error, while other failures preserve the underlying diagnostic for
    /// inspection.
    fn finish(
        &self,
        record: &mut Record,
        result: Result<()>,
        interrupt: &AtomicBool,
    ) -> Result<()> {
        if self.cancelled(interrupt) {
            self.transition(record, Status::Cancelled)?;
            anyhow::bail!("run cancelled");
        }
        if let Err(error) = result {
            record.error = Some(format!("{error:#}"));
            self.transition(record, Status::Failed)?;
            return Err(error);
        }
        self.transition(record, Status::Succeeded)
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
