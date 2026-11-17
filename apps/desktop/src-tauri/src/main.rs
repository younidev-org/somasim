//! Desktop IPC. Model and execution semantics live in the shared Rust crates.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use somasim_model::Sources;
use somasim_runtime::{Frame, Record, Results, Run, validate_sources};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, State};

type Ipc<T> = std::result::Result<T, String>;

/// Translate a backend result into the desktop command response. Preserve the error chain in
/// the string so the UI can show both the failing operation and its underlying cause.
fn ipc<T>(result: Result<T>) -> Ipc<T> {
    result.map_err(|error| format!("{error:#}"))
}

/// Load an editable model by its bundled example ID. The YAML text is embedded at build time
/// so examples work in installed copies of Studio without a repository checkout.
#[tauri::command]
fn example(model: &str) -> Ipc<Sources> {
    // Bundle the same editable files used by the CLI and regression tests.
    let (environment, cells, experiment) = match model {
        "cell-division" => (
            include_str!("../../../../models/cell-division/environment.yaml"),
            include_str!("../../../../models/cell-division/cells.yaml"),
            include_str!("../../../../models/cell-division/experiment.yaml"),
        ),
        "oxygen-spheroid" => (
            include_str!("../../../../models/oxygen-spheroid/environment.yaml"),
            include_str!("../../../../models/oxygen-spheroid/cells.yaml"),
            include_str!("../../../../models/oxygen-spheroid/experiment.yaml"),
        ),
        "assignment-1" => (
            include_str!("../../../../models/assignment-1/environment.yaml"),
            include_str!("../../../../models/assignment-1/cells.yaml"),
            include_str!("../../../../models/assignment-1/experiment.yaml"),
        ),
        "tumor-spheroid" => (
            include_str!("../../../../models/tumor-spheroid/environment.yaml"),
            include_str!("../../../../models/tumor-spheroid/cells.yaml"),
            include_str!("../../../../models/tumor-spheroid/experiment.yaml"),
        ),
        "renal-tumor" => (
            include_str!("../../../../models/renal-tumor/environment.yaml"),
            include_str!("../../../../models/renal-tumor/cells.yaml"),
            include_str!("../../../../models/renal-tumor/experiment.yaml"),
        ),
        _ => return Err("Unknown bundled example".into()),
    };
    Ok(Sources {
        environment: environment.into(),
        cells: cells.into(),
        experiment: experiment.into(),
    })
}

/// Read the source documents from a model directory selected in Studio. The editor receives
/// the original text so opening a model preserves comments and lets users repair invalid
/// input.
#[tauri::command]
fn open_model(path: PathBuf) -> Ipc<Sources> {
    ipc(Sources::read(&path))
}

/// Write the current editor buffers to a fresh model directory. Directory creation fails if
/// the destination exists, which protects an existing project from being overwritten.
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

/// Validate the current editor buffers with the same checks used at launch. Return condition
/// IDs in declaration order so the condition picker reflects the model that passed validation.
#[tauri::command]
fn validate_model(sources: Sources) -> Ipc<Vec<String>> {
    ipc((|| {
        Ok(validate_sources(&sources)?
            .experiment
            .conditions
            .iter()
            .map(|condition| condition.id.clone())
            .collect())
    })())
}

// Keep Studio open until the current run has stopped or completed.
#[derive(Default)]
struct Active(Arc<AtomicBool>);

/// Reserve the Studio run slot, prepare a recorded run from editor text, and return its
/// directory for polling. Execute on a blocking worker to keep the UI responsive and release
/// the slot if preparation fails or execution returns.
#[tauri::command]
fn launch(
    app: AppHandle,
    active: State<'_, Active>,
    sources: Sources,
    condition: Option<String>,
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
            Run::prepare(&runs.join(id.to_string()), &sources, condition.as_deref())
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
        // Polling and cancellation must remain available while the CPU solver runs.
        tauri::async_runtime::spawn_blocking(move || {
            let _ = run.execute(&AtomicBool::new(false));
            flag.store(false, Ordering::Release);
        });
        Ok(path)
    })())
}

#[derive(Serialize)]
struct Inspection {
    record: Record,
    log: String,
    /// Saved runtime report, when available.
    timing_report: Option<String>,
}

/// Read a run record and its recent log for progress polling. Reopen the directory for every
/// request so the UI can inspect archived runs and observe updates from the worker.
#[tauri::command]
fn inspect(path: PathBuf) -> Ipc<Inspection> {
    ipc((|| {
        let run = Run::open(&path)?;
        // The executor writes timing data before publishing a terminal status.
        let record = run.record()?;
        // Avoid rereading the artifact during progress polling.
        let timing_report = match record.status {
            somasim_runtime::Status::Succeeded
            | somasim_runtime::Status::Failed
            | somasim_runtime::Status::Cancelled => run.timing_report()?,
            _ => None,
        };
        Ok(Inspection {
            record,
            timing_report,
            log: run.logs()?,
        })
    })())
}

/// Request cooperative cancellation of a recorded run. Use inspection to observe the eventual
/// terminal status because a successful request only writes the stop marker.
#[tauri::command]
fn stop(path: PathBuf) -> Ipc<()> {
    ipc(Run::open(&path).and_then(|run| run.stop()))
}

/// Load the completed run index for playback. The runtime gates this call on success so the
/// timeline receives the finalized set of snapshots.
#[tauri::command]
fn results(path: PathBuf) -> Ipc<Results> {
    ipc(Run::open(&path).and_then(|run| run.results()))
}

/// Load the frame for an exact saved step from the run index. Pass a listed step rather than
/// the timeline slider position because the sampling interval can skip steps.
#[tauri::command]
fn snapshot(path: PathBuf, step: u32) -> Ipc<Frame> {
    ipc(Run::open(&path).and_then(|run| run.frame(step)))
}

/// Open the completed run’s export folder with the platform file manager. The runtime selects
/// the location from the recorded engine, which lets archived runs use their historical
/// layout.
#[tauri::command]
fn open_exports(path: PathBuf) -> Ipc<()> {
    ipc((|| {
        let folder = Run::open(&path)?.exports()?;
        #[cfg(target_os = "windows")]
        let (opener, folder) = ("explorer.exe", dunce::simplified(&folder));
        #[cfg(target_os = "macos")]
        let opener = "open";
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let opener = "xdg-open";
        Command::new(opener)
            .arg(folder)
            .spawn()
            .context("opening exports")?;
        Ok(())
    })())
}

/// Register Studio commands and start the Tauri event loop. While the worker owns the active
/// flag, intercept close requests so the simulation can finish recording its outcome.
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
