//! Desktop IPC. Model and execution semantics live in the shared Rust crates.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use somasim_model::{Model, Sources};
use somasim_runtime::{Engine, Frame, Record, Results, Run, Status};
use somasim_validator::validate;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, State};

type Ipc<T> = std::result::Result<T, String>;

fn ipc<T>(result: Result<T>) -> Ipc<T> {
    result.map_err(|error| format!("{error:#}"))
}

#[tauri::command]
fn example(model: &str) -> Ipc<Sources> {
    // Bundle the same editable files used by the CLI and regression tests.
    let (environment, cells, experiment) = match model {
        "cell-division" => (
            include_str!("../../../../models/cell-division/environment.yaml"),
            include_str!("../../../../models/cell-division/cells.yaml"),
            include_str!("../../../../models/cell-division/experiment.yaml"),
        ),
        "tumor-spheroid" => (
            include_str!("../../../../models/tumor-spheroid/environment.yaml"),
            include_str!("../../../../models/tumor-spheroid/cells.yaml"),
            include_str!("../../../../models/tumor-spheroid/experiment.yaml"),
        ),
        _ => return Err("Unknown bundled example".into()),
    };
    Ok(Sources {
        environment: environment.into(),
        cells: cells.into(),
        experiment: experiment.into(),
    })
}

#[tauri::command]
fn open_model(path: PathBuf) -> Ipc<Sources> {
    ipc(Sources::read(&path))
}

#[tauri::command]
fn save_copy(path: PathBuf, sources: Sources) -> Ipc<()> {
    ipc((|| {
        fs::create_dir(&path).with_context(|| format!("creating {}", path.display()))?;
        for (name, content) in [
            ("environment.yaml", sources.environment),
            ("cells.yaml", sources.cells),
            ("experiment.yaml", sources.experiment),
        ] {
            fs::write(path.join(name), content)?;
        }
        Ok(())
    })())
}

#[tauri::command]
fn validate_model(sources: Sources) -> Ipc<Vec<String>> {
    ipc((|| {
        let model = validate(Model::parse(&sources)?)?;
        Ok(model
            .experiment
            .conditions
            .iter()
            .map(|condition| condition.id.clone())
            .collect())
    })())
}

// Keep the process supervisor alive until the current run has stopped or completed.
#[derive(Default)]
struct Active(Arc<AtomicBool>);

#[tauri::command]
fn launch(
    app: AppHandle,
    active: State<'_, Active>,
    sources: Sources,
    condition: String,
) -> Ipc<PathBuf> {
    ipc((|| {
        ensure!(
            active
                .0
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok(),
            "a Studio run is already active"
        );
        let prepare = || -> Result<Run> {
            let runs = app.path().app_data_dir()?.join("runs");
            fs::create_dir_all(&runs)?;
            let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
            Run::prepare(
                &runs.join(id.to_string()),
                &sources,
                &condition,
                Engine::Container,
            )
        };
        let run = match prepare() {
            Ok(run) => run,
            Err(error) => {
                active.0.store(false, Ordering::Release);
                return Err(error);
            }
        };
        let path = run.path().to_owned();
        let flag = active.0.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let interrupt = AtomicBool::new(false);
            let _ = run
                .build(&interrupt)
                .and_then(|()| run.execute_built(&interrupt));
            flag.store(false, Ordering::Release);
        });
        Ok(path)
    })())
}

#[derive(Serialize)]
struct Inspection {
    record: Record,
    log: String,
}

#[tauri::command]
fn inspect(path: PathBuf) -> Ipc<Inspection> {
    ipc((|| {
        let run = Run::open(&path)?;
        Ok(Inspection {
            record: run.record()?,
            log: run.logs()?,
        })
    })())
}

#[tauri::command]
fn stop(path: PathBuf) -> Ipc<()> {
    ipc(Run::open(&path).and_then(|run| run.stop()))
}

#[tauri::command]
fn results(path: PathBuf) -> Ipc<Results> {
    ipc(Run::open(&path).and_then(|run| run.results()))
}

#[tauri::command]
fn snapshot(path: PathBuf, step: u32) -> Ipc<Frame> {
    ipc(Run::open(&path).and_then(|run| run.frame(step)))
}

#[tauri::command]
fn open_exports(path: PathBuf) -> Ipc<()> {
    ipc((|| {
        let run = Run::open(&path)?;
        ensure!(
            run.record()?.status == Status::Succeeded,
            "run exports are available after completion"
        );
        let folder = run.path().join(Path::new("project/native/somasim-engine"));
        Command::new("xdg-open")
            .arg(folder)
            .spawn()
            .context("opening exports")?;
        Ok(())
    })())
}

fn main() {
    tauri::Builder::default()
        .manage(Active::default())
        .invoke_handler(tauri::generate_handler![
            example,
            open_model,
            save_copy,
            validate_model,
            launch,
            inspect,
            stop,
            results,
            snapshot,
            open_exports
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Active>().0.load(Ordering::Acquire)
            {
                api.prevent_close();
            }
        })
        .run(tauri::generate_context!())
        .expect("running SomaSim Studio");
}
