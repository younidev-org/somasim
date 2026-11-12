//! Exercises the Rust simulator through the public CLI without external commands.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

#[test]
fn runs_the_division_example_without_external_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("division");
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/cell-division");
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .arg("run")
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
fn runs_the_tumor_and_immune_model() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("tumor");
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/tumor-spheroid");
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .args(["run", "--condition", "reduced"])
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
    let index: Value =
        serde_json::from_slice(&fs::read(output.join("results/index.json")).unwrap()).unwrap();
    let snapshots = index["snapshots"].as_array().unwrap();
    assert_eq!(snapshots[0]["counts"], serde_json::json!([1000, 100]));
    let last = &snapshots[6];
    assert_eq!(last["time_min"], 30.0);
    assert_eq!(last["counts"][1], 100);
    assert!(last["counts"][0].as_u64().unwrap() < 1000);
    assert_eq!(last["arrested"][0], last["counts"][0]);
}

#[test]
fn runs_both_oxygen_supplies_and_exports_the_field() {
    let tmp = tempfile::tempdir().unwrap();
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/oxygen-spheroid");
    for (condition, supply) in [("normal", 40.0), ("reduced", 8.0)] {
        let output = tmp.path().join(condition);
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .args(["run", "--condition", condition])
            .arg(&model)
            .arg(&output)
            .env("PATH", tmp.path())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let index: Value =
            serde_json::from_slice(&fs::read(output.join("results/index.json")).unwrap()).unwrap();
        let snapshots = index["snapshots"].as_array().unwrap();
        assert_eq!(snapshots.len(), 7);
        assert_eq!(snapshots[0]["total"], 12);
        assert_eq!(
            snapshots[0]["field_range_um"],
            serde_json::json!([supply, supply])
        );
        let last = &snapshots[6];
        assert!(last["field_range_um"][0].as_f64().unwrap() < supply);
        assert_eq!(last["field_range_um"][1], supply);
        if condition == "normal" {
            assert!(last["total"].as_u64().unwrap() > 12);
            assert_eq!(last["arrested"], serde_json::json!([0]));
        } else {
            assert_eq!(last["total"], 12);
            assert_eq!(last["arrested"], serde_json::json!([12]));
        }
        assert!(output.join("vtk/oxygen.pvd").is_file());
        assert!(output.join("vtk/oxygen-30.vti").is_file());
    }
}
