//! The run record must preserve sources and report failures for later inspection.

use somasim_model::Sources;
use somasim_runtime::{Run, Status};
use std::{fs, path::Path};

/// Prepare a run and check the recorded inputs against the source text. A second attempt at
/// the same path must fail so existing scientific output cannot be overwritten.
#[test]
fn preparation_preserves_inputs_and_never_reuses_a_run_directory() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/tumor-spheroid");
    let sources = Sources::read(&model).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("run");
    let run = Run::prepare(&path, &sources, Some("normal")).unwrap();
    let record = run.record().unwrap();
    assert_eq!(record.status, Status::Prepared);
    assert_eq!(record.condition, "normal");
    assert_eq!(record.seed, 42);
    assert_eq!(
        fs::read_to_string(path.join("inputs/cells.yaml")).unwrap(),
        sources.cells
    );
    assert!(Run::prepare(&path, &sources, Some("reduced")).is_err());
    assert_eq!(run.record().unwrap().condition, "normal");
    assert!(run.stop().is_err());
}

/// Read an archived run using only its recorded files. This protects playback and export
/// discovery from assumptions about the engine installed today.
#[test]
fn opens_archived_results_without_an_engine_installation() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path();
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/cell-division");
    let sources = Sources::read(&model).unwrap();
    let run = Run::prepare(&path.join("run"), &sources, None).unwrap();
    let path = run.path();
    let mut record = serde_json::to_value(run.record().unwrap()).unwrap();
    record["engine"] = serde_json::json!("container");
    record["status"] = serde_json::json!("succeeded");
    record["native"] = serde_json::json!("untrusted-path");
    fs::write(path.join("run.json"), record.to_string()).unwrap();
    fs::create_dir(path.join("results")).unwrap();
    fs::write(path.join("results/index.json"), r#"{"populations":["colony"],"snapshots":[{"step":0,"time_min":0,"total":1,"counts":[1],"arrested":[0],"field_range_um":[40,40]}]}"#).unwrap();
    fs::write(path.join("results/0.json"), r#"{"step":0,"time_min":0,"field_range_um":[40,40],"cells":[{"position_um":[0,0,0],"diameter_um":8,"population":0,"arrested":false}]}"#).unwrap();

    let archive = Run::open(path).unwrap();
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

/// An invalid physical step interval must fail source validation before the
/// supervisor creates a run directory or hands anything to the engine.
#[test]
fn invalid_time_step_is_rejected_before_run_preparation() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/cell-division");
    let mut sources = Sources::read(&model).unwrap();
    let step_line = sources
        .experiment
        .lines()
        .find(|line| line.starts_with("time_step_min:"))
        .unwrap();
    sources.experiment = sources
        .experiment
        .replacen(step_line, "time_step_min: 0", 1);
    let work = tempfile::tempdir().unwrap();
    let output = work.path().join("run");

    let result = Run::prepare(&output, &sources, None);

    assert!(result.is_err_and(|error| format!("{error:#}").contains("time_step_min")));
    assert!(!output.exists());
}
