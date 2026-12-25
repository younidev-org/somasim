//! Desktop IPC. Model and execution semantics live in the shared Rust crates.

#[cfg(target_os = "linux")]
mod desktop_icon;

// GTK supplies the themed window decoration on Linux.
#[cfg(target_os = "linux")]
mod title_bar;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use somasim_project::{EXTENSION, Project};
use somasim_runtime::{ModelInput, Record, Run, RunOptions, WorkerRequest};
use std::{
    fs,
    io::Write,
    path::Path,
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
mod authoring;
// Keep native dialogs and file copy operations at the desktop boundary.
mod files;
mod playback;
mod screenshot;
use files::{choose_path, copy_exports};
use playback::{playback_assets, playback_dataset, results, snapshot};
use screenshot::save_screenshot;

use authoring::{preview_model, validate_model};
use tauri::{AppHandle, Manager, State, Theme, WebviewWindow};

type Ipc<T> = std::result::Result<T, String>;

/// Translate a backend result into the desktop command response. Preserve the error chain in
/// the string so the UI can show both the failing operation and its underlying cause.
fn ipc<T>(result: Result<T>) -> Ipc<T> {
    result.map_err(|error| format!("{error:#}"))
}

/// Apply Studio's appearance to the native window as well as the webview.
///
/// # Parameters
/// - `window`: Studio window that requested the appearance change.
/// - `theme`: Current light or dark theme selected in Studio.
///
/// # Returns
/// Success once the desktop runtime accepts the theme.
///
/// # Errors
/// Reports a failure to communicate with the native window.
#[tauri::command]
fn set_window_theme(window: WebviewWindow, theme: Theme) -> Ipc<()> {
    ipc((|| {
        // Keep native controls and system widgets aligned with the selected appearance.
        window
            .set_theme(Some(theme))
            .context("setting the native window theme")?;
        // Some Linux decorations follow the desktop theme even after a theme request.
        // Style the installed GTK header on the UI thread so its palette still matches.
        #[cfg(target_os = "linux")]
        {
            let native = window.clone();
            window.run_on_main_thread(move || {
                if let Err(error) = title_bar::apply(&native, theme) {
                    eprintln!("Could not update the Studio title bar: {error:#}");
                }
            })?;
        }
        Ok(())
    })())
}

/// Load the authored source for a bundled example. Embed standalone models and
/// the source of sample archives so Studio works offline in installed builds.
///
/// # Parameters
/// - `model`: Bundled example identifier.
///
/// # Returns
/// Editable Soma source.
///
/// # Errors
/// Reports an unknown example.
#[tauri::command]
fn example(model: &str) -> Ipc<&'static str> {
    // Keep the example IDs synchronized with the Studio selector.
    match model {
        "cell-division" => Ok(include_str!(
            "../../../../examples/projects/cell-division/model.soma"
        )),
        "assignment-2" => Ok(include_str!(
            "../../../../examples/projects/assignment-2/model.soma"
        )),
        "bacteria-kidney" => Ok(include_str!(
            "../../../../examples/projects/bacteria-kidney/model.soma"
        )),
        _ => Err("Unknown bundled example".into()),
    }
}

/// Open model text using the same format routing as the CLI. The editor can
/// display incomplete source so the user can fix it.
///
/// # Parameters
/// - `path`: Standalone .soma file or .somaproj archive.
///
/// # Returns
/// Editable source text from the selected file.
///
/// # Errors
/// Reports file, format, or archive errors.
#[tauri::command]
fn open_model(path: PathBuf) -> Ipc<String> {
    ipc(ModelInput::read(&path).map(|input| input.source))
}

/// Save a new model file without replacing an existing destination.
///
/// # Parameters
/// - `path`: New Soma source file or project archive.
/// - `source`: Current editor text, including incomplete drafts.
///
/// # Errors
/// Reports invalid destinations and write failures.
#[tauri::command]
fn save_copy(path: PathBuf, source: String) -> Ipc<()> {
    ipc(write_model(&path, source, false))
}

/// Save edits to the opened model, retaining the archive manifest when applicable.
///
/// # Parameters
/// - `path`: Existing model file selected by the editor.
/// - `source`: Edited model text.
///
/// # Errors
/// Reports a missing file, invalid archive, or write failure.
#[tauri::command]
fn save_model(path: PathBuf, source: String) -> Ipc<()> {
    ipc(write_model(&path, source, true))
}

/// Publish a complete document next to its destination so readers see a single replacement.
///
/// # Parameters
/// - `path`: Destination file.
/// - `source`: Draft or validated Soma text.
/// - `replace`: Whether the editor is saving its existing document.
///
/// # Errors
/// Reports unsupported formats, invalid destinations, and write failures.
fn write_model(path: &Path, source: String, replace: bool) -> Result<()> {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some(EXTENSION) if replace => {
            // Retain the manifest and its chosen internal model filename.
            let mut project = Project::open(path)?;
            project.model = source;
            project.save(path)
        }
        Some(EXTENSION) => Project::new(source).create(path),
        Some("soma") => {
            if replace {
                // Ensure saves target an existing standalone model.
                ModelInput::read_soma(path)?;
            }
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let mut temp = tempfile::NamedTempFile::new_in(parent)?;
            temp.write_all(source.as_bytes())?;
            if replace {
                temp.persist(path).context("saving model")?;
            } else {
                temp.persist_noclobber(path).context("saving model copy")?;
            }
            Ok(())
        }
        _ => anyhow::bail!("expected a .soma source file or .somaproj project archive"),
    }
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
    source: String,
    condition: Option<String>,
    threads: Option<WorkerRequest>,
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
            // Keep unsaved editor text as the exact archived source for this run.
            let input = ModelInput {
                source,
                label: "model.soma".into(),
            };
            Run::prepare_with(
                &runs.join(id.to_string()),
                &input,
                condition.as_deref(),
                RunOptions {
                    threads,
                    ..RunOptions::default()
                },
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
    let context = tauri::generate_context!();
    #[cfg(target_os = "linux")]
    {
        let app_id = &context.config().identifier;
        // Set the GDK window identity before Tauri creates its first native window.
        // GTK's application ID and GDK's program name are independent.
        gtk::glib::set_prgname(Some(app_id.as_str()));
        gtk::init().expect("initializing the Studio GTK display");
        gtk::gdk::set_program_class(app_id);
        if let Err(error) = desktop_icon::register(app_id) {
            eprintln!("Could not register the Studio desktop icon: {error:#}");
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Active::default())
        .setup(|app| {
            // GTK requires the header to be installed while the main window is still hidden.
            let window = app
                .get_webview_window("main")
                .context("finding the Studio window")?;
            #[cfg(target_os = "linux")]
            {
                use webkit2gtk::WebViewExt;

                if let Err(error) = title_bar::install(&window) {
                    eprintln!("Could not install the Studio title bar: {error:#}");
                }
                // WebKitGTK can change page zoom before JavaScript sees a gesture.
                if let Err(error) = window.with_webview(|webview| {
                    let view = webview.inner();
                    view.connect_zoom_level_notify(|view| {
                        if view.zoom_level() != 1.0 {
                            view.set_zoom_level(1.0);
                        }
                    });
                    view.set_zoom_level(1.0);
                }) {
                    eprintln!("Could not lock Studio page zoom: {error:#}");
                }
            }
            // Show the main window once the platform decoration is ready.
            window.show()?;
            if let Err(error) = window.maximize() {
                eprintln!("Could not maximize the Studio window: {error:#}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_window_theme,
            example,
            open_model,
            save_copy,
            save_model,
            preview_model,
            validate_model,
            launch,
            inspect,
            stop,
            results,
            snapshot,
            playback_assets,
            playback_dataset,
            save_screenshot,
            choose_path,
            copy_exports,
            open_exports
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Active>().0.load(Ordering::Acquire)
            {
                api.prevent_close();
            }
        })
        .run(context)
        .expect("running SomaSim Studio");
}

#[cfg(test)]
mod tests {
    use super::{example, open_model, save_copy, validate_model};

    /// Validate all embedded examples and round-trip a Studio copy in each format.
    #[test]
    fn studio_opens_and_saves_soma_models() {
        let directory = tempfile::tempdir().unwrap();
        for name in ["cell-division", "bacteria-kidney", "assignment-2"] {
            let source = example(name).unwrap();
            let super::authoring::Validation::Valid {
                conditions,
                steps,
                time_step_min,
                founders,
            } = validate_model(source.into()).unwrap()
            else {
                panic!("Invalid bundled example {name}");
            };
            assert!(!conditions.is_empty(), "{name}");
            // The overview must describe the validated model across different examples.
            if name == "cell-division" {
                assert_eq!((founders, steps, time_step_min), (1, 120, 1.0));
            } else if name == "assignment-2" {
                assert_eq!(founders, 760);
            }
        }
        let source = example("cell-division").unwrap();
        for filename in ["copy.soma", "copy.somaproj"] {
            let path = directory.path().join(filename);
            save_copy(path.clone(), source.into()).unwrap();
            assert_eq!(open_model(path.clone()).unwrap(), source);
            assert!(save_copy(path, "replacement".into()).is_err());
        }
        assert!(open_model(directory.path().into()).is_err());
    }
}
