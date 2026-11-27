//! Verify archive authoring and relocation through the public CLI.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

/// Project initialization can store an incomplete draft. Validation and execution must
/// report identical source diagnostics without reserving a run directory.
///
/// # Panics
/// Panics if packing loses draft text or either command bypasses project source validation.
#[test]
fn authored_project_draft_preserves_source_diagnostics() {
    let workspace = tempfile::tempdir().unwrap();
    let model = workspace.path().join("draft.soma");
    let archive = workspace.path().join("draft.somaproj");
    let output = workspace.path().join("run");
    let draft = include_str!("../../language/examples/founder.soma")
        .replace("Diameter = 8 um", "Diameter = 8 min");
    fs::write(&model, &draft).unwrap();
    run(&["project", "pack", path(&model), path(&archive)]);
    assert_eq!(run(&["project", "source", path(&archive)]), draft);

    // Capture both errors to verify that preparation uses the same validation boundary.
    let invoke = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .args(args)
            .output()
            .unwrap();
        assert!(!result.status.success());
        String::from_utf8(result.stderr).unwrap()
    };
    let diagnostic = invoke(&["validate", path(&archive)]);
    assert_eq!(diagnostic, invoke(&["run", path(&archive), path(&output)]));
    assert!(diagnostic.contains("INVALID_UNIT"));
    assert!(diagnostic.contains("draft.somaproj/model.soma:14:"));
    assert!(!output.exists());
}

/// Exercise an actual edit before relocation. Reopening the same archive at a
/// new path must preserve its resolved inputs and every completed output.
#[test]
fn edited_founder_project_reopens_and_runs_identically_after_relocation() {
    let temp = tempfile::tempdir().unwrap();
    let founder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../language/examples/founder.soma");
    let project = temp.path().join("founder.somaproj");
    run(&["project", "pack", path(&founder), path(&project)]);
    let original = run(&["project", "source", path(&project)]);
    let edited = original.replace("Growth = 16 um3/min", "Growth = 20 um3/min");
    assert_ne!(edited, original);
    let edit = temp.path().join("edited.soma");
    fs::write(&edit, &edited).unwrap();
    run(&["project", "update", path(&project), path(&edit)]);
    assert_eq!(run(&["project", "source", path(&project)]), edited);
    run(&["validate", path(&project)]);
    let before = temp.path().join("before");
    run(&["run", path(&project), path(&before)]);
    assert_eq!(
        read_json(&before.join("resolved.json"))["populations"][0]["growth_um3_per_step"],
        20.0
    );

    // Move the edited archive to another directory and remove the external edit
    // from the workflow. The archive contains everything required for a repeat run.
    fs::remove_file(edit).unwrap();
    let destination = temp.path().join("relocated");
    fs::create_dir(&destination).unwrap();
    let moved = destination.join("moved.somaproj");
    fs::rename(project, &moved).unwrap();
    assert_eq!(run(&["project", "source", path(&moved)]), edited);
    run(&["validate", path(&moved)]);
    let after = temp.path().join("after");
    run(&["run", path(&moved), path(&after)]);

    // Reopen through the same version-checked index reader used for Studio playback.
    let reopen = |directory: &Path| -> Value {
        let metadata: Value = serde_json::from_str(&run(&["inspect", path(directory)])).unwrap();
        assert_eq!(metadata["status"], "succeeded");
        assert_eq!(metadata["seed"], 42);
        serde_json::from_str(&run(&["inspect", path(directory), "--results"])).unwrap()
    };
    let reopened = reopen(&before);
    assert_eq!(reopened, read_json(&before.join("results/index.json")));
    assert_eq!(reopened, reopen(&after));
    assert_eq!(
        fs::read(before.join("resolved.json")).unwrap(),
        fs::read(after.join("resolved.json")).unwrap()
    );
    for directory in ["inputs", "results", "vtk"] {
        let from = before.join(directory);
        let to = after.join(directory);
        let names = |directory: &Path| {
            fs::read_dir(directory)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<std::collections::BTreeSet<_>>()
        };
        let expected = names(&from);
        assert!(!expected.is_empty());
        assert_eq!(expected, names(&to));
        for name in expected {
            assert_eq!(
                fs::read(from.join(&name)).unwrap(),
                fs::read(to.join(&name)).unwrap(),
                "{directory}/{name:?}"
            );
        }
    }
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
        // The archive and engine run in-process without external command helpers.
        .env("PATH", "")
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

/// Verify that the packaged projects run and produce their documented controls.
#[test]
fn bundled_projects_match_sources_and_exercise_their_controls() {
    let temp = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    for (name, conditions) in [
        ("cell-division", &["standard"][..]),
        ("assignment-2", &[][..]),
        ("bacteria-kidney", &["supplied", "unsupplied"][..]),
    ] {
        let directory = root.join(name);
        let archive = directory.join(format!("{name}.somaproj"));
        let source = run(&["project", "source", path(&archive)]);
        // A checked-in archive may be regenerated from this editable source.
        assert_eq!(
            source,
            fs::read_to_string(directory.join("model.soma")).unwrap()
        );
        let validation = run(&["validate", path(&archive)]);
        if name == "assignment-2" {
            // The long Assignment 2 run has separate seeded placement and Studio coverage.
            assert!(validation.contains("8 conditions"));
            continue;
        }
        let counts: Vec<_> = conditions
            .iter()
            .map(|condition| {
                let output = temp.path().join(format!("{name}-{condition}"));
                run(&[
                    "run",
                    path(&archive),
                    path(&output),
                    "--condition",
                    condition,
                ]);
                let index = read_json(&output.join("results/index.json"));
                let last = index["snapshots"].as_array().unwrap().last().unwrap();
                last["counts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|count| count.as_u64().unwrap())
                    .collect::<Vec<_>>()
            })
            .collect();
        match name {
            "cell-division" => assert_eq!(counts[0], [128]),
            // For each supply comparison, the first condition supports more growth.
            _ => assert!(counts[0][0] > counts[1][0], "{name}: {counts:?}"),
        }
    }
}

/// Decode a saved result or resolved configuration for assertions.
///
/// # Parameters
/// - `path`: File emitted by a completed run.
///
/// # Returns
/// The decoded run artifact.
///
/// # Panics
/// Panics if the artifact is missing or malformed.
fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Compare a batch job to a standalone replay using the same seed and condition.
#[test]
fn batch_preserves_independent_results_and_worker_metadata() {
    let work = tempfile::tempdir().unwrap();
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/projects/bacteria-kidney/model.soma");
    let batch = work.path().join("batch");
    run(&[
        "batch",
        path(&model),
        path(&batch),
        "--threads",
        "3",
        "--seed",
        "13",
        "--seed",
        "14",
    ]);
    let found = read_json(&batch.join("batch.json"));
    assert_eq!(found["execution"]["requested_threads"], 3);
    let runs = found["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 4);
    assert!(runs.iter().all(|entry| entry["status"] == "succeeded"));

    let standalone = work.path().join("standalone");
    run(&[
        "run",
        path(&model),
        path(&standalone),
        "--condition",
        "supplied",
        "--seed",
        "14",
        "--threads",
        "2",
    ]);
    let record = read_json(&standalone.join("run.json"));
    assert_eq!(record["seed"], 14);
    assert_eq!(record["execution"]["requested_threads"], 2);
    for file in [
        "results/index.json",
        "results/0.json",
        "vtk/cells-12.vtp",
        "vtk/field-nutrient-12.vti",
    ] {
        assert_eq!(
            fs::read(standalone.join(file)).unwrap(),
            fs::read(batch.join("supplied-14").join(file)).unwrap()
        );
    }
    assert_ne!(
        fs::read(batch.join("supplied-13/results/0.json")).unwrap(),
        fs::read(batch.join("supplied-14/results/0.json")).unwrap()
    );
}
