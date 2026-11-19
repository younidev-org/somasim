//! Verify archive authoring and relocation through the public CLI.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

/// Exercise the ordinary CLI and capture an archived run's resolved inputs.
#[test]
fn founder_archive_survives_relocation_and_matches_standalone_source() {
    let temp = tempfile::tempdir().unwrap();
    let founder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../language/examples/founder.soma");
    let project = temp.path().join("founder.somaproj");
    run(&["project", "pack", path(&founder), path(&project)]);
    let moved = temp.path().join("moved.somaproj");
    fs::rename(project, &moved).unwrap();
    run(&["validate", path(&moved)]);
    for (model, dest) in [(&founder, "standalone"), (&moved, "archive")] {
        run(&["run", path(model), path(&temp.path().join(dest))]);
    }
    for relative in [
        "resolved.json",
        "results/index.json",
        "vtk/cells-120.vtp",
        "vtk/field-oxygen-120.vti",
    ] {
        assert_eq!(
            fs::read(temp.path().join("standalone").join(relative)).unwrap(),
            fs::read(temp.path().join("archive").join(relative)).unwrap(),
            "{relative}"
        );
    }
    assert_eq!(
        run(&["project", "source", path(&moved)]),
        fs::read_to_string(founder).unwrap()
    );
}

/// Insert each bundled definition and verify an edit to a seeded template
/// reaches the shared engine configuration after saving and reopening.
#[test]
fn template_parameter_edits_reach_resolved_model() {
    let temp = tempfile::tempdir().unwrap();
    let founder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../language/examples/founder.soma");
    let project = temp.path().join("templates.somaproj");
    run(&["project", "pack", path(&founder), path(&project)]);
    for template in [
        "spherical-cell-v1",
        "tumor-v1",
        "bacterium-v1",
        "oxygen-response-v1",
    ] {
        run(&["project", "add-template", path(&project), template]);
    }
    let source = run(&["project", "source", path(&project)]);
    // A duplicate declaration must fail validation without publishing a replacement archive.
    let original = fs::read(&project).unwrap();
    let duplicate = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .args([
            "project",
            "add-template",
            path(&project),
            "spherical-cell-v1",
        ])
        .output()
        .unwrap();
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("DUPLICATE_DECLARATION"));
    assert_eq!(fs::read(&project).unwrap(), original);
    let edit = temp.path().join("edit.soma");
    let populated = format!(
        "{source}\nPOPULATION sample OF spherical_cell:\n    Count = 1\n    Center = [30, 0, 0] um\n    Radius = 0 um\n"
    );
    for (growth, label) in [(16.0, "before"), (12.0, "after")] {
        let model = populated
            .replace(
                "CELL spherical_cell:\n    Diameter = 8 um\n    Growth = 16 um3/min",
                &format!(
                    "CELL spherical_cell:\n    Diameter = 8 um\n    Growth = {growth} um3/min"
                ),
            )
            .replace("Steps = 120", "Steps = 2");
        fs::write(&edit, model).unwrap();
        run(&["project", "update", path(&project), path(&edit)]);
        let dest = temp.path().join(label);
        run(&["run", path(&project), path(&dest)]);
        let resolved: Value =
            serde_json::from_slice(&fs::read(dest.join("resolved.json")).unwrap()).unwrap();
        assert_eq!(
            resolved["populations"][1]["growth_um3_per_step"].as_f64(),
            Some(growth)
        );
    }
}

/// Call the standalone binary without invoking an archive tool or shell.
fn run(args: &[&str]) -> String {
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

/// Convert the UTF-8 test fixture path for the CLI argument list.
fn path(path: &Path) -> &str {
    path.to_str().unwrap()
}
