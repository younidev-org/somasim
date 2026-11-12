//! Shared Linux runtime for generating, building, stopping, and inspecting runs.

mod process;
mod results;
mod rust_backend;

pub use results::{Frame, Results};
pub use rust_backend::validate_rust;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use somasim_compiler::{ENGINE_IMAGE, ENGINE_VERSION, generate};
use somasim_model::{Model, Sources};
use somasim_validator::validate;
use std::{
    fs::{self, File, OpenOptions},
    io::{BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

const DECODER: &str = include_str!("../../../backends/biodynamo/templates/read_vtk.py");
const STOP_FILE: &str = ".stop";

/// Rootless Podman is the reference path. Native mode uses a sourced BioDynaMo installation.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    #[default]
    Container,
    Native,
    Rust,
}

impl Engine {
    fn exports(self) -> &'static str {
        match self {
            Self::Rust => "vtk",
            Self::Container | Self::Native => "project/native/somasim-engine",
        }
    }
}

/// The status in run.json is atomically replaced at each phase transition.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Prepared,
    Building,
    Built,
    Running,
    Converting,
    Succeeded,
    Failed,
    Cancelled,
}

impl Status {
    pub fn active(self) -> bool {
        matches!(self, Self::Building | Self::Running | Self::Converting)
    }
}

/// Persistent run metadata. Output paths are relative to the run directory.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Record {
    pub version: u32,
    pub status: Status,
    pub error: Option<String>,
    pub condition: String,
    pub engine: Engine,
    pub expected_engine_version: String,
    pub engine_version: Option<String>,
    pub seed: u32,
    pub threads: u32,
    pub steps: u32,
    pub snapshot_interval: u32,
    pub time_step_min: f64,
    pub field: String,
    pub populations: Vec<String>,
    pub inputs: String,
    pub native: String,
    pub logs: String,
    pub results: String,
}

/// A directory containing a generated project, original inputs, and outputs.
#[derive(Clone, Debug)]
pub struct Run {
    root: PathBuf,
}

impl Run {
    /// Validate and create a fresh, self-contained run directory.
    pub fn prepare(
        path: &Path,
        sources: &Sources,
        condition: &str,
        engine: Engine,
    ) -> Result<Self> {
        let model = validate(Model::parse(sources)?)?;
        if engine == Engine::Rust {
            validate_rust(&model)?;
        }
        ensure!(
            model
                .experiment
                .conditions
                .iter()
                .any(|item| item.id == condition),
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
            engine,
            expected_engine_version: if engine == Engine::Rust {
                somasim_core::VERSION
            } else {
                ENGINE_VERSION
            }
            .into(),
            engine_version: None,
            seed: model.experiment.seed,
            threads: model.experiment.threads,
            steps: model.experiment.steps,
            snapshot_interval: model.experiment.snapshot_interval,
            time_step_min: model.experiment.time_step_min,
            field: model.environment.field.name.clone(),
            populations: model
                .cells
                .populations
                .iter()
                .map(|population| population.id.clone())
                .collect(),
            inputs: "inputs".into(),
            native: engine.exports().into(),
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
            if engine != Engine::Rust {
                generate(&model, condition, &run.root.join("project"))?;
                fs::write(run.root.join("project/read_vtk.py"), DECODER)?;
            }
            File::create(run.root.join("run.log"))?;
            Ok(())
        };
        if let Err(error) = prepare_files() {
            let mut record = record;
            run.finish(
                &mut record,
                Err(error),
                Status::Prepared,
                &AtomicBool::new(false),
            )?;
        } else {
            run.save(&record)?;
        }
        Ok(run)
    }

    /// Open a run for inspection or a subsequent build or execution.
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

    /// The backend's export directory for a completed run.
    pub fn exports(&self) -> Result<PathBuf> {
        let record = self.record()?;
        ensure!(
            record.status == Status::Succeeded,
            "run exports are available after completion"
        );
        Ok(self.root.join(record.engine.exports()))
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

    /// Build a prepared run. The run directory remains inspectable after any failure.
    pub fn build(&self, interrupt: &AtomicBool) -> Result<()> {
        let _lock = self.lock()?;
        let mut record = self.record()?;
        ensure!(
            record.status == Status::Prepared,
            "expected a prepared run, got {:?}",
            record.status
        );
        self.transition(&mut record, Status::Building)?;
        if record.engine == Engine::Rust {
            record.engine_version = Some(somasim_core::VERSION.into());
            return self.finish(&mut record, Ok(()), Status::Built, interrupt);
        }
        let work = (|| -> Result<()> {
            let version_command = self.command(&record, &["biodynamo", "--version"])?;
            let version = process::execute(self, version_command, interrupt, true)?;
            let version = version.trim();
            ensure!(
                version == ENGINE_VERSION || version.starts_with("v1.04.0-1101305"),
                "expected BioDynaMo {ENGINE_VERSION} (1101305), found {version:?}"
            );
            record.engine_version = Some(version.into());
            self.save(&record)?;
            self.execute(
                &record,
                &[
                    "cmake",
                    "-S",
                    ".",
                    "-B",
                    "build",
                    "-DCMAKE_BUILD_TYPE=Release",
                ],
                interrupt,
            )?;
            self.execute(
                &record,
                &["cmake", "--build", "build", "--parallel", "2"],
                interrupt,
            )
        })();
        self.finish(&mut record, work, Status::Built, interrupt)
    }

    /// Execute the built simulation and index the native VTK output.
    pub fn execute_built(&self, interrupt: &AtomicBool) -> Result<()> {
        let _lock = self.lock()?;
        let mut record = self.record()?;
        ensure!(
            record.status == Status::Built,
            "expected a built run, got {:?}",
            record.status
        );
        self.transition(&mut record, Status::Running)?;
        let work = (|| -> Result<()> {
            if record.engine == Engine::Rust {
                let sources = Sources::read(&self.root.join("inputs"))?;
                let model = validate(Model::parse(&sources)?)?;
                validate_rust(&model)?;
                return rust_backend::run(&self.root, &record, &model, || {
                    self.cancelled(interrupt)
                });
            }
            self.execute(
                &record,
                &[
                    "/usr/bin/time",
                    "-f",
                    "%e,%M",
                    "-o",
                    "engine-time.csv",
                    "./build/somasim-engine",
                ],
                interrupt,
            )?;
            self.transition(&mut record, Status::Converting)?;
            self.execute(
                &record,
                &[
                    "pvpython",
                    "read_vtk.py",
                    "native/somasim-engine",
                    "frames.jsonl",
                    &record.field,
                    &record.steps.to_string(),
                    &record.snapshot_interval.to_string(),
                ],
                interrupt,
            )?;
            let input = BufReader::new(File::open(self.root.join("project/frames.jsonl"))?);
            results::convert(&self.root, &record, input, || self.cancelled(interrupt))
        })();
        self.finish(&mut record, work, Status::Succeeded, interrupt)
    }

    /// Ask the process supervising this run to stop, regardless of entry point.
    pub fn stop(&self) -> Result<()> {
        ensure!(self.record()?.status.active(), "run is not active");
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
        success: Status,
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
        self.transition(record, success)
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

    fn command(&self, record: &Record, args: &[&str]) -> Result<Command> {
        let project = self.root.join("project");
        let mut command = match record.engine {
            Engine::Container => {
                let path = project
                    .to_str()
                    .context("container project path must be valid UTF-8")?;
                ensure!(
                    !path.contains(':'),
                    "container project path cannot contain ':'"
                );
                let mut command = Command::new("podman");
                command
                    .args([
                        "run",
                        "--rm",
                        "--init",
                        "--pull=never",
                        "--network=none",
                        "--sig-proxy=true",
                        "--volume",
                        &format!("{path}:/work:Z"),
                        "--env",
                        &format!("OMP_NUM_THREADS={}", record.threads),
                        ENGINE_IMAGE,
                    ])
                    .args(args);
                command
            }
            Engine::Native => {
                let program = if args[0] == "pvpython" {
                    std::env::var_os("ParaView_DIR")
                        .context("source thisbdm.sh to set ParaView_DIR")?
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("ParaView_DIR must be UTF-8"))?
                        + "/bin/pvpython"
                } else {
                    args[0].to_owned()
                };
                let mut command = Command::new(program);
                command
                    .args(&args[1..])
                    .env("OMP_NUM_THREADS", record.threads.to_string());
                command
            }
            Engine::Rust => anyhow::bail!("Rust backend does not execute external commands"),
        };
        command.current_dir(project);
        Ok(command)
    }

    fn execute(&self, record: &Record, args: &[&str], interrupt: &AtomicBool) -> Result<()> {
        process::execute(self, self.command(record, args)?, interrupt, false).map(|_| ())
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("reading {}", path.display()))
}
