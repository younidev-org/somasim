//! The run record must preserve sources and report failures for later inspection.

use somasim_model::Sources;
use somasim_runtime::{Engine, Run, Status};
use std::{fs, path::Path};

#[test]
fn preparation_preserves_inputs_and_never_reuses_a_run_directory() {
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/tumor-spheroid");
    let sources = Sources::read(&model).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("run");
    let run = Run::prepare(&path, &sources, "normal", Engine::Native).unwrap();
    let record = run.record().unwrap();
    assert_eq!(record.status, Status::Prepared);
    assert_eq!(record.condition, "normal");
    assert_eq!(record.seed, 42);
    assert_eq!(
        fs::read_to_string(path.join("inputs/cells.yaml")).unwrap(),
        sources.cells
    );
    assert!(Run::prepare(&path, &sources, "reduced", Engine::Native).is_err());
    assert_eq!(run.record().unwrap().condition, "normal");
    assert!(run.stop().is_err());
}
