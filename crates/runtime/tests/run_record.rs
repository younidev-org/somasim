//! The run record must preserve sources and report failures for later inspection.

use somasim_runtime::{ModelInput, Run, Status};
use std::{fs, sync::atomic::AtomicBool};

/// Preserve the execution diagnostic if a stop is pending but setup fails before polling it.
///
/// # Panics
/// Panics if a pending stop hides the setup error or the failed run appears playable.
#[test]
fn reports_setup_failure_even_when_interrupted() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("run");
    let run = Run::prepare_input(&path, &founder_input(), None).unwrap();
    // Block creation of the VTK directory without races or platform-specific permissions.
    fs::write(path.join("vtk"), "blocked").unwrap();
    let error = run.execute(&AtomicBool::new(true)).unwrap_err();
    assert!(
        error.to_string().contains("creating VTK output directory"),
        "{error:#}"
    );

    let reopened = Run::open(&path).unwrap();
    let record = reopened.record().unwrap();
    assert_eq!(record.status, Status::Failed);
    assert_eq!(record.engine_version, Some(record.expected_engine_version));
    assert!(
        record
            .error
            .unwrap()
            .contains("creating VTK output directory")
    );
    assert!(reopened.results().is_err());
    let report: serde_json::Value =
        serde_json::from_str(&reopened.timing_report().unwrap().unwrap()).unwrap();
    assert_eq!(report["completed_steps"], 0);
    assert!(report["wall_seconds"]["setup"].is_null());
    assert_eq!(fs::read_to_string(path.join("vtk")).unwrap(), "blocked");
}

/// Prepare a run and check the recorded inputs against the source text. A second attempt at
/// the same path must fail so existing scientific output cannot be overwritten.
#[test]
fn preparation_preserves_inputs_and_never_reuses_a_run_directory() {
    let sources = founder_input();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("run");
    let run = Run::prepare_input(&path, &sources, Some("standard")).unwrap();
    let record = run.record().unwrap();
    assert_eq!(record.status, Status::Prepared);
    assert_eq!(record.condition, "standard");
    assert_eq!(record.seed, 42);
    assert_eq!(
        fs::read_to_string(path.join("inputs/model.soma")).unwrap(),
        sources.source
    );
    assert!(Run::prepare_input(&path, &sources, Some("standard")).is_err());
    assert_eq!(run.record().unwrap().condition, "standard");
    assert!(run.stop().is_err());
}

/// Read an archived run using only its recorded files. This protects playback and export
/// discovery from assumptions about the engine installed today.
#[test]
fn opens_archived_results_without_an_engine_installation() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let sources = founder_input();
    let run = Run::prepare_input(&path.join("run"), &sources, None).unwrap();
    let path = run.path();
    let mut record = serde_json::to_value(run.record().unwrap()).unwrap();
    record["engine"] = serde_json::json!("container");
    record["status"] = serde_json::json!("succeeded");
    record.as_object_mut().unwrap().remove("language_version");
    record["native"] = serde_json::json!("untrusted-path");
    fs::write(path.join("run.json"), record.to_string()).unwrap();
    fs::create_dir(path.join("results")).unwrap();
    fs::write(path.join("results/index.json"), r#"{"populations":["colony"],"snapshots":[{"step":0,"time_min":0,"total":1,"counts":[1],"arrested":[0],"field_range_um":[40,40]}]}"#).unwrap();
    fs::write(path.join("results/0.json"), r#"{"step":0,"time_min":0,"field_range_um":[40,40],"cells":[{"position_um":[0,0,0],"diameter_um":8,"population":0,"arrested":false}]}"#).unwrap();

    let archive = Run::open(path).unwrap();
    // Version-one viewer files predate the explicit index tag.
    let historical_index = archive.results().unwrap();
    assert_eq!(historical_index.schema_version, 1);
    assert_eq!(historical_index.snapshots[0].total, 1);
    assert_eq!(archive.timing_report().unwrap(), None);
    let report = r#"{"total_seconds":1.25}"#;
    fs::write(path.join("timing.json"), report).unwrap();
    assert_eq!(archive.timing_report().unwrap().as_deref(), Some(report));
    assert_eq!(archive.frame(0).unwrap().cells[0].id, None);
    assert_eq!(
        archive.exports().unwrap(),
        path.join("project/native/somasim-engine")
    );
    assert!(
        archive
            .execute(&std::sync::atomic::AtomicBool::new(false))
            .is_err()
    );
    assert!(!path.join(".lock").exists());
}

/// Reject an unknown result format before interpreting its timeline or frame layout.
///
/// # Panics
/// Panics if the future index can be read or the runtime loses its version diagnostic.
#[test]
fn unsupported_result_schema_is_reported_before_playback() {
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("run");
    let run = Run::prepare_input(&path, &founder_input(), None).unwrap();
    run.execute(&AtomicBool::new(false)).unwrap();
    // Keep the version marker while changing the payload layout to simulate a future writer.
    fs::write(
        path.join("results/index.json"),
        r#"{"schema_version":999,"timeline":[]}"#,
    )
    .unwrap();

    let reopened = Run::open(&path).unwrap();
    assert_eq!(reopened.record().unwrap().status, Status::Succeeded);
    for error in [
        reopened.results().unwrap_err(),
        reopened.frame(0).unwrap_err(),
    ] {
        assert!(
            error
                .to_string()
                .contains("unsupported result schema version 999"),
            "{error:#}"
        );
    }
}

/// An invalid physical step interval must fail source validation before the
/// supervisor creates a run directory or hands anything to the engine.
#[test]
fn invalid_time_step_is_rejected_before_run_preparation() {
    let mut sources = founder_input();
    sources.source = sources
        .source
        .replace("TimeStep = 1 min", "TimeStep = 0 min");
    let work = tempfile::tempdir().unwrap();
    let output = work.path().join("run");

    let result = Run::prepare_input(&output, &sources, None);

    assert!(result.is_err_and(|error| format!("{error:#}").contains("time_step_min")));
    assert!(!output.exists());
}

/// Reopen a completed coupled run and check metadata and matching result
/// timestamps, field summaries, stable cell IDs, and population slots.
#[test]
fn completed_run_reopens_with_resolved_configuration() {
    let sources = ModelInput {
        source: include_str!("../../../tests/fixtures/language/coupled.soma").into(),
        label: "coupled.soma".into(),
    };
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("run");
    let run = Run::prepare_input(&path, &sources, None).unwrap();
    run.execute(&std::sync::atomic::AtomicBool::new(false))
        .unwrap();

    let configuration: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("resolved.json")).unwrap()).unwrap();
    assert_eq!(configuration["output_schema_version"], 1);
    assert_eq!(configuration["language_version"], 1);
    assert_eq!(configuration["engine_version"], somasim_core::VERSION);
    assert_eq!(configuration["execution_mode"], "sequential");
    assert_eq!(configuration["threads"], 1);
    assert_eq!(configuration["condition"], "standard");
    assert_eq!(configuration["seed"], 42);
    assert_eq!(configuration["time_step_min"], 0.5);
    assert_eq!(configuration["units"]["concentration"], "µM");
    assert_eq!(
        configuration["fields"][0]["boundary"]["policy"],
        "zero_flux"
    );
    assert_eq!(configuration["fields"][0]["diffusion_step"], 0.0125);
    let secretion = configuration["populations"][0]["field_rules"][0]["secrete_um_per_step"]
        .as_f64()
        .unwrap();
    assert!((secretion - 5.0).abs() < 1e-12);
    assert_eq!(configuration["populations"][1]["name"], "receivers");

    let reopened = Run::open(&path).unwrap();
    let saved_index: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("results/index.json")).unwrap()).unwrap();
    assert_eq!(
        saved_index["schema_version"],
        configuration["output_schema_version"]
    );
    let index = reopened.results().unwrap();
    assert_eq!(index.populations, ["senders", "receivers"]);
    let playback = reopened.playback_assets().unwrap();
    assert_eq!(playback.fields, ["cue", "nutrient"]);
    assert_eq!(
        serde_json::to_value(playback.regions).unwrap(),
        configuration["regions"]
    );
    assert_eq!(
        reopened.playback_dataset(0, None).unwrap().unwrap(),
        fs::read(path.join("vtk/cells-0.vtp")).unwrap()
    );
    assert_eq!(
        reopened.playback_dataset(0, Some("cue")).unwrap().unwrap(),
        fs::read(path.join("vtk/field-cue-0.vti")).unwrap()
    );
    assert!(reopened.playback_dataset(u32::MAX, None).is_err());
    assert!(reopened.playback_dataset(0, Some("../run")).is_err());
    fs::remove_file(path.join("vtk/cells-0.vtp")).unwrap();
    assert!(reopened.playback_dataset(0, None).unwrap().is_none());
    assert_eq!(reopened.frame(0).unwrap().step, 0);
    for entry in index.snapshots {
        let frame = reopened.frame(entry.step).unwrap();
        assert_eq!(frame.time_min, f64::from(entry.step) * 0.5);
        assert_eq!(frame.field_ranges_um, entry.field_ranges_um);
        assert_eq!(frame.cells.len(), entry.total);
        for (slot, cell) in frame.cells.iter().enumerate() {
            assert_eq!(cell.id, Some(slot as u64 + 1));
            assert_eq!(cell.population, slot);
        }
    }
}

/// Preview a regional fixture and check the same seeded cells against the first run export.
#[test]
fn preview_matches_first_frame_and_resolved_regions() {
    let source = ModelInput {
        source: include_str!("../../../tests/fixtures/engine/tumor-lung/model.soma").into(),
        label: "model.soma".into(),
    };
    let preview = source.preview(Some("supplied")).unwrap();
    assert!(!preview.regions.is_empty());
    assert!(source.preview(Some("unknown")).is_err());
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("run");
    let run = Run::prepare_input(&path, &source, Some("supplied")).unwrap();
    run.execute(&AtomicBool::new(false)).unwrap();

    // Compare the serialized coordinates without another floating-point conversion.
    let frame = fs::read_to_string(path.join("results/0.json")).unwrap();
    let cells = serde_json::to_string(&preview.cells).unwrap();
    assert!(frame.contains(&format!("\"cells\":{cells}")));
    assert_eq!(preview.populations, run.results().unwrap().populations);
    let resolved: serde_json::Value =
        serde_json::from_slice(&fs::read(path.join("resolved.json")).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(preview.regions).unwrap(),
        resolved["regions"]
    );
}

/// Use the standalone authored founder for supervision and archive compatibility checks.
fn founder_input() -> ModelInput {
    ModelInput {
        source: include_str!("../../language/examples/founder.soma").into(),
        label: "founder.soma".into(),
    }
}

/// Stop an active multicore run through its persisted stop marker before any final result is published.
#[test]
fn parallel_run_publishes_cancellation() {
    use somasim_runtime::RunOptions;
    use std::time::{Duration, Instant};

    let work = tempfile::tempdir().unwrap();
    let mut input = founder_input();
    // Keep the worker alive without adding unbounded numbers of cells or snapshots.
    input.source = input
        .source
        .replace("Growth = 16 um3/min", "Growth = 0 um3/min")
        .replace("    DivideAt = 10 um\n", "")
        .replace("Steps = 120", "Steps = 100000000")
        .replace("SnapshotInterval = 2", "SnapshotInterval = 100000000");
    let run = Run::prepare_with(
        &work.path().join("cancel"),
        &input,
        None,
        RunOptions {
            threads: Some(somasim_runtime::WorkerRequest::Count(2)),
            seed: None,
        },
    )
    .unwrap();
    let interrupt = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| run.execute(&interrupt));
        let timeout = Instant::now() + Duration::from_secs(10);
        while !run.path().join("results/0.json").exists() {
            if worker.is_finished() || Instant::now() > timeout {
                interrupt.store(true, std::sync::atomic::Ordering::Relaxed);
                panic!("worker did not publish its starting snapshot");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        run.stop().unwrap();
        assert!(
            worker
                .join()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("cancelled")
        );
    });
    let record = run.record().unwrap();
    assert_eq!(record.status, Status::Cancelled);
    assert!(record.error.is_none());
    assert_eq!(record.execution.unwrap().requested_threads, 2);
    assert!(run.results().is_err());
}

/// A failing condition must not suppress another batch job's results. An interrupted
/// batch must publish each job's cancelled record, including work that was still queued.
#[test]
fn batch_reports_failed_and_cancelled_jobs() {
    use somasim_runtime::run_batch;
    let work = tempfile::tempdir().unwrap();
    let mut input = founder_input();
    // The bad condition activates a nonfinite rule expression on its first step.
    input.source = input.source.replace(
        "CELL founder:",
        r#"CELL founder:
    State:
        reading = 0
    Rule check:
        When Field(oxygen) > 45 uM:
            Set State(reading) = 1 / 0"#,
    ) + "\nCONDITION bad:\n    For oxygen:\n        Initial = 50 uM\n        Boundary = 50 uM\n";
    let finished = run_batch(
        &work.path().join("mixed"),
        &input,
        &[],
        &[17],
        Some(somasim_runtime::WorkerRequest::Count(2)),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(
        finished
            .runs
            .iter()
            .map(|entry| entry.status)
            .collect::<Vec<_>>(),
        [Status::Succeeded, Status::Failed]
    );
    assert!(
        finished.runs[1]
            .error
            .as_ref()
            .unwrap()
            .contains("nonfinite")
    );

    let stopped = run_batch(
        &work.path().join("cancelled"),
        &input,
        &[],
        &[17, 18],
        Some(somasim_runtime::WorkerRequest::Count(2)),
        &AtomicBool::new(true),
    )
    .unwrap();
    assert_eq!(stopped.runs.len(), 4);
    assert!(
        stopped
            .runs
            .iter()
            .all(|entry| entry.status == Status::Cancelled)
    );
}

/// Malformed summaries must fail before Studio indexes population slots or seeks a step.
#[test]
fn rejects_inconsistent_archived_timelines_and_frames() {
    use serde_json::json;
    let work = tempfile::tempdir().unwrap();
    let run = Run::prepare_input(&work.path().join("run"), &founder_input(), None).unwrap();
    run.execute(&AtomicBool::new(false)).unwrap();
    let directory = run.path().join("results");
    let index = directory.join("index.json");
    let original = fs::read(&index).unwrap();
    let valid: serde_json::Value = serde_json::from_slice(&original).unwrap();
    for (pointer, value) in [
        ("/snapshots", json!([])),
        ("/snapshots/1/step", json!(0)),
        ("/snapshots/1/time_min", json!(0)),
        ("/snapshots/0/counts", json!([])),
        ("/snapshots/0/arrested", json!([2])),
        ("/snapshots/0/total", json!(0)),
        ("/snapshots/0/field_ranges_um", json!({"oxygen": [4, 2]})),
    ] {
        let mut broken = valid.clone();
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        broken.pointer_mut(parent).unwrap()[key] = value;
        fs::write(&index, broken.to_string()).unwrap();
        assert!(run.results().is_err(), "accepted invalid {pointer}");
    }
    fs::write(index, original).unwrap();
    let frame = directory.join("0.json");
    let original: serde_json::Value = serde_json::from_slice(&fs::read(&frame).unwrap()).unwrap();
    for (pointer, value) in [
        ("/step", json!(1)),
        ("/time_min", json!(1)),
        ("/cells", json!([])),
        ("/cells/0/population", json!(5)),
        ("/cells/0/arrested", json!(true)),
    ] {
        let mut broken = original.clone();
        *broken.pointer_mut(pointer).unwrap() = value;
        fs::write(&frame, broken.to_string()).unwrap();
        assert!(run.frame(0).is_err(), "accepted invalid {pointer}");
    }
}

/// Studio compares the decoded JSON times to the original Float64 VTK timestamps.
#[test]
fn fractional_timestamps_survive_index_round_trip() {
    let mut input = founder_input();
    input.source = input
        .source
        .replace("TimeStep = 1 min", "TimeStep = 0.1 min");
    let work = tempfile::tempdir().unwrap();
    let run = Run::prepare_input(&work.path().join("run"), &input, None).unwrap();
    run.execute(&AtomicBool::new(false)).unwrap();
    for sample in run.results().unwrap().snapshots {
        assert_eq!(sample.time_min, f64::from(sample.step) * 0.1);
    }
}
