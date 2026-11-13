//! Persistent run supervision shared by the CLI and Studio.

mod results;
mod simulation;
mod vtk;

pub use results::{Frame, Results};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use somasim_model::{Model, Sources};
use somasim_validator::{ValidatedModel, validate};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const STOP_FILE: &str = ".stop";
const ENGINE: &str = "rust";

/// Parse and validate the YAML and reject colonies above the engine's capacity.
pub fn validate_sources(sources: &Sources) -> Result<ValidatedModel> {
    let model = validate(Model::parse(sources)?)?;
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub field: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    pub populations: Vec<String>,
    pub inputs: String,
    pub native: String,
    pub logs: String,
    pub results: String,
}

/// A directory containing the original model, run state, and results.
#[derive(Clone, Debug)]
pub struct Run {
    root: PathBuf,
}

impl Run {
    /// Validate and create a fresh, self-contained run directory.
    pub fn prepare(path: &Path, sources: &Sources, condition: Option<&str>) -> Result<Self> {
        let model = validate_sources(sources)?;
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
            inputs: "inputs".into(),
            native: "vtk".into(),
            logs: "run.log".into(),
            results: "results".into(),
        };
        let prepare_files = || -> Result<()> {
            let inputs = run.root.join("inputs");
            fs::create_dir(&inputs)?;
            for (name, content) in [
                ("environment.yaml", &sources.environment),
                ("cells.yaml", &sources.cells),
                ("experiment.yaml", &sources.experiment),
            ] {
                fs::write(inputs.join(name), content)?;
            }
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

    /// Open a recorded run for inspection or cancellation.
    pub fn open(path: &Path) -> Result<Self> {
        let run = Self {
            root: path
                .canonicalize()
                .with_context(|| format!("opening {}", path.display()))?,
        };
        run.record()?;
        Ok(run)
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    pub fn record(&self) -> Result<Record> {
        read_json(&self.root.join("run.json"))
    }

    /// The fixed export directory for a completed run, including archived runs.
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

    /// Return the most recent log text for progress and failure diagnosis.
    pub fn logs(&self) -> Result<String> {
        use std::io::Read;
        let mut file = File::open(self.root.join("run.log"))?;
        let offset = file.metadata()?.len().saturating_sub(65_536);
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take(65_536).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Execute a prepared model under an exclusive lock and persist the outcome.
    pub fn execute(&self, interrupt: &AtomicBool) -> Result<()> {
        ensure!(
            self.record()?.engine == ENGINE,
            "archived runs are read-only"
        );
        let _lock = self.lock()?;
        let mut record = self.record()?;
        ensure!(
            record.status == Status::Prepared,
            "expected a prepared run, got {:?}",
            record.status
        );
        record.engine_version = Some(somasim_core::VERSION.into());
        self.transition(&mut record, Status::Running)?;
        let work = (|| {
            let sources = Sources::read(&self.root.join("inputs"))?;
            let model = validate_sources(&sources)?;
            simulation::run(&self.root, &record, &model, || self.cancelled(interrupt))
        })();
        self.finish(&mut record, work, interrupt)
    }

    /// Ask the process supervising this run to stop, regardless of entry point.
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

    pub fn results(&self) -> Result<Results> {
        ensure!(
            self.record()?.status == Status::Succeeded,
            "results are available after a successful run"
        );
        read_json(&self.root.join("results/index.json"))
    }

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

    fn transition(&self, record: &mut Record, status: Status) -> Result<()> {
        record.status = status;
        self.save(record)
    }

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

    fn save(&self, record: &Record) -> Result<()> {
        let mut staged = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer_pretty(&mut staged, record)?;
        staged.write_all(b"\n")?;
        staged.persist(self.root.join("run.json"))?;
        Ok(())
    }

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

    fn cancelled(&self, interrupt: &AtomicBool) -> bool {
        interrupt.load(Ordering::Relaxed) || self.root.join(STOP_FILE).exists()
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("reading {}", path.display()))
}
