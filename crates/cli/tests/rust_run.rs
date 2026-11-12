//! Runs the native backend through the same public CLI used for BioDynaMo.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

#[test]
fn rust_backend_runs_the_division_example_without_external_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("division");
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/cell-division");
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .args(["run", "--backend", "rust"])
        .arg(model)
        .arg(&output)
        .env("PATH", tmp.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let json = |file: &str| -> Value {
        serde_json::from_slice(&fs::read(output.join(file)).unwrap()).unwrap()
    };
    assert_eq!(json("run.json")["engine"], "rust");
    assert_eq!(json("run.json")["status"], "succeeded");
    let index = json("results/index.json");
    let snapshots = index["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), 61);
    assert_eq!(snapshots[0]["total"], 1);
    assert_eq!(snapshots[60]["time_min"], 120.0);
    assert_eq!(snapshots[60]["total"], 128);
    assert_eq!(json("results/0.json")["cells"][0]["id"], 1);
    assert!(
        fs::read_to_string(output.join("vtk/cells.pvd"))
            .unwrap()
            .contains("file=\"cells-120.vtp\"")
    );
    assert!(output.join("results/counts.csv").is_file());
}

#[test]
fn rust_backend_rejects_active_oxygen_before_creating_a_run() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("tumor");
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/tumor-spheroid");
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .args(["run", "--backend", "rust", "--condition", "normal"])
        .arg(model)
        .arg(&output)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("uniform, inert field"));
    assert!(!output.exists());
}
