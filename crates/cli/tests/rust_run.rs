//! Exercises the Rust simulator through the public CLI without external commands.

use serde_json::Value;
use std::{fs, path::Path, process::Command};

/// Run the bundled founder model with the Rust CLI and inspect its saved outputs. This
/// exercises the supported standalone execution path and division timeline.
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

/// Execute the mixed-population model and read back its metrics. The fixture exercises
/// interacting populations through validation, stepping, and export.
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

/// Run both conditions from the same model and check field exports and their biological
/// outcomes. The shared inputs isolate the effect of the configured oxygen supply.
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

/// Execute the same model twice with a final step outside the sampling interval. Compare
/// artifacts and require both step zero and the final step in the timeline.
#[test]
fn records_initial_and_off_interval_final_frames_reproducibly() {
    let tmp = tempfile::tempdir().unwrap();
    let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/cell-division");
    let model = tmp.path().join("model");
    fs::create_dir(&model).unwrap();
    for file in ["cells.yaml", "environment.yaml"] {
        fs::copy(original.join(file), model.join(file)).unwrap();
    }
    let experiment = fs::read_to_string(original.join("experiment.yaml")).unwrap();
    fs::write(
        model.join("experiment.yaml"),
        experiment.replace("steps: 120", "steps: 21"),
    )
    .unwrap();

    let run = |name| {
        let output = tmp.path().join(name);
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .arg("run")
            .arg(&model)
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        output
    };
    let first = run("first");
    let second = run("second");
    for directory in ["results", "vtk"] {
        for entry in fs::read_dir(first.join(directory)).unwrap() {
            let entry = entry.unwrap();
            assert_eq!(
                fs::read(entry.path()).unwrap(),
                fs::read(second.join(directory).join(entry.file_name())).unwrap(),
                "{directory}/{}",
                entry.file_name().to_string_lossy(),
            );
        }
    }
    let index: Value =
        serde_json::from_slice(&fs::read(first.join("results/index.json")).unwrap()).unwrap();
    let times: Vec<_> = index["snapshots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| frame["time_min"].as_f64().unwrap())
        .collect();
    assert_eq!(
        times,
        [
            0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 21.0
        ]
    );
}

/// Run the two-field signaling fixture through the CLI. The saved frames show when the
/// receiver first responds and that the other field still has its own update rules.
#[test]
fn named_fields_deliver_a_signal_on_the_next_step() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("run");
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/engine/signaling");
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .arg("run")
        .arg(model)
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let index: Value =
        serde_json::from_slice(&fs::read(output.join("results/index.json")).unwrap()).unwrap();
    let frames = index["snapshots"].as_array().unwrap();
    assert_eq!(frames[1]["arrested"], serde_json::json!([0, 1]));
    assert_eq!(frames[2]["arrested"], serde_json::json!([0, 0]));
    assert_eq!(
        frames[1]["field_ranges_um"],
        serde_json::json!({"cue": [0.0, 2.0], "nutrient": [4.5, 10.0]})
    );
    assert_eq!(
        frames[2]["field_ranges_um"],
        serde_json::json!({"cue": [0.0, 4.0], "nutrient": [1.75, 10.0]})
    );
    for field in ["cue", "nutrient"] {
        assert!(output.join(format!("vtk/field-{field}.pvd")).is_file());
        assert!(output.join(format!("vtk/field-{field}-2.vti")).is_file());
    }
    let csv = fs::read_to_string(output.join("results/counts.csv")).unwrap();
    assert!(
        csv.lines()
            .next()
            .unwrap()
            .ends_with("min_cue_um,max_cue_um,min_nutrient_um,max_nutrient_um")
    );
    assert!(csv.lines().last().unwrap().ends_with(",0,4,1.75,10"));
}

/// Compare supplied and unsupplied conditions with the same seed and population. Changes in
/// saved cell fate and field values trace the effect to regional supply.
#[test]
fn regional_supply_changes_cell_response_in_the_same_model() {
    let tmp = tempfile::tempdir().unwrap();
    let model =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/engine/regional-fields");
    for (condition, expected_max, expected_arrest) in [
        ("supplied", [2.0, 4.0, 6.0], 0),
        ("unsupplied", [2.0, 2.0, 2.0], 1),
    ] {
        let output = tmp.path().join(condition);
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .args(["run", "--condition", condition])
            .arg(&model)
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let index: Value =
            serde_json::from_slice(&fs::read(output.join("results/index.json")).unwrap()).unwrap();
        for (frame, maximum) in index["snapshots"]
            .as_array()
            .unwrap()
            .iter()
            .zip(expected_max)
        {
            assert_eq!(
                frame["field_ranges_um"]["nutrient"],
                serde_json::json!([0.0, maximum])
            );
        }
        assert_eq!(index["snapshots"][1]["arrested"], serde_json::json!([1]));
        assert_eq!(
            index["snapshots"][2]["arrested"],
            serde_json::json!([expected_arrest])
        );
    }
}

/// Run the Studio preset and verify that local supply and local killing affect different cells.
#[test]
fn renal_tumor_example_combines_regional_supply_and_immune_killing() {
    let tmp = tempfile::tempdir().unwrap();
    let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/renal-tumor");
    for (condition, near_arrested) in [("supplied", false), ("unsupplied", true)] {
        let output = tmp.path().join(condition);
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .args(["run", "--condition", condition])
            .arg(&model)
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let frame = |step| -> Value {
            serde_json::from_slice(&fs::read(output.join(format!("results/{step}.json"))).unwrap())
                .unwrap()
        };
        assert_eq!(frame(0)["cells"].as_array().unwrap().len(), 4);
        let early = frame(1);
        let survivors = early["cells"].as_array().unwrap();
        let ids: Vec<_> = survivors
            .iter()
            .map(|cell| cell["id"].as_u64().unwrap())
            .collect();
        assert_eq!(ids, [1, 2, 4]);
        assert_eq!(survivors[0]["arrested"], true);
        let later = frame(2);
        assert_eq!(later["cells"][0]["arrested"], near_arrested);
        assert_eq!(later["cells"][1]["arrested"], true);
        let first_diameter = survivors[0]["diameter_um"].as_f64().unwrap();
        let later_diameter = later["cells"][0]["diameter_um"].as_f64().unwrap();
        assert_eq!(later_diameter > first_diameter, !near_arrested);
    }
}

/// Run equivalent amount-based exchange on two grids. Convert the observed concentration
/// changes back to amount to verify resolution scaling and available-uptake limits.
#[test]
fn amount_exchange_balances_across_grid_resolutions() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/engine/signaling");
    let model = tmp.path().join("model");
    fs::create_dir(&model).unwrap();
    let environment = fs::read_to_string(fixture.join("environment.yaml")).unwrap();
    let cells = fs::read_to_string(fixture.join("cells.yaml")).unwrap();
    let experiment = fs::read_to_string(fixture.join("experiment.yaml")).unwrap();
    fs::write(model.join("experiment.yaml"), experiment).unwrap();
    fs::write(
        model.join("cells.yaml"),
        cells
            .replace("secrete_um_per_min: 2", "secrete_fmol_per_min: 0.001")
            .replace("consume_um_per_min: 1", "consume_fmol_per_min: 0.001"),
    )
    .unwrap();

    for (resolution, volume_um3, cue_max, nutrient_min) in
        [(5, 1000.0, 1.0, 9.0), (9, 125.0, 8.0, 2.0)]
    {
        fs::write(
            model.join("environment.yaml"),
            environment
                .replace("resolution: 5", &format!("resolution: {resolution}"))
                .replace("decay_per_min: 0.5", "decay_per_min: 0"),
        )
        .unwrap();
        let output = tmp.path().join(format!("run-{resolution}"));
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .arg("run")
            .arg(&model)
            .arg(&output)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let index: Value =
            serde_json::from_slice(&fs::read(output.join("results/index.json")).unwrap()).unwrap();
        let frames = index["snapshots"].as_array().unwrap();
        let after = &frames[1]["field_ranges_um"];
        assert_eq!(after["cue"], serde_json::json!([0.0, cue_max]));
        assert_eq!(after["nutrient"], serde_json::json!([nutrient_min, 10.0]));
        assert!((after["cue"][1].as_f64().unwrap() * volume_um3 * 1e-6 - 0.001).abs() < 1e-12);
        assert!(
            ((10.0 - after["nutrient"][0].as_f64().unwrap()) * volume_um3 * 1e-6 - 0.001).abs()
                < 1e-12
        );
        let expected_remaining = if resolution == 5 { 8.0 } else { 0.0 };
        assert_eq!(
            frames[2]["field_ranges_um"]["nutrient"],
            serde_json::json!([expected_remaining, 10.0])
        );
    }
}

/// Request force mechanics in a model and verify that a capped step reaches the CLI export.
#[test]
fn spherical_mechanics_is_selected_from_the_experiment() {
    let tmp = tempfile::tempdir().unwrap();
    let model = tmp.path().join("model");
    let output = tmp.path().join("run");
    fs::create_dir(&model).unwrap();
    fs::write(
        model.join("environment.yaml"),
        "schema_version: 1\nbounds_um: [-20, 20]\nfields: [{name: signal, resolution: 3, diffusion_um2_per_min: 0, decay_per_min: 0}]\n",
    ).unwrap();
    fs::write(
        model.join("cells.yaml"),
        r#"schema_version: 1
types: [{id: cell, diameter_um: 8}]
populations:
  - {id: left, cell_type: cell, count: 1, center_um: [-1, 0, 0], radius_um: 0}
  - {id: right, cell_type: cell, count: 1, center_um: [1, 0, 0], radius_um: 0}
"#,
    )
    .unwrap();
    fs::write(
        model.join("experiment.yaml"),
        r#"schema_version: 1
seed: 42
threads: 1
time_step_min: 100
steps: 1
snapshot_interval: 1
capabilities: [mechanics, diffusion]
spherical_mechanics: {adherence: 0, max_displacement_um: 0.25}
conditions:
  - id: standard
    fields: {signal: {initial_um: 0, boundary_um: 0}}
"#,
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .arg("run")
        .arg(&model)
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let frame: Value =
        serde_json::from_slice(&fs::read(output.join("results/1.json")).unwrap()).unwrap();
    assert_eq!(
        frame["cells"][0]["position_um"],
        serde_json::json!([-1.25, 0.0, 0.0])
    );
    assert_eq!(
        frame["cells"][1]["position_um"],
        serde_json::json!([1.25, 0.0, 0.0])
    );

    // Separate the pair beyond the preset cutoff so this run exercises the override
    // in both candidate lookup and the force kernel.
    let cells_path = model.join("cells.yaml");
    let cells = fs::read_to_string(&cells_path).unwrap();
    fs::write(
        &cells_path,
        cells
            .replace("[-1, 0, 0]", "[-6, 0, 0]")
            .replace("[1, 0, 0]", "[6, 0, 0]"),
    )
    .unwrap();
    let experiment_path = model.join("experiment.yaml");
    let experiment = fs::read_to_string(&experiment_path).unwrap();
    fs::write(&experiment_path, experiment.replace(
        "spherical_mechanics: {adherence: 0, max_displacement_um: 0.25}",
        "spherical_mechanics: {preset: biodynamo-sphere-v1, interaction_margin_um: 3, attraction: 0, adherence: 0, max_displacement_um: 0.25}",
    )).unwrap();
    let output = tmp.path().join("overridden");
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .arg("run")
        .arg(&model)
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let frame: Value =
        serde_json::from_slice(&fs::read(output.join("results/1.json")).unwrap()).unwrap();
    assert_eq!(
        frame["cells"][0]["position_um"],
        serde_json::json!([-6.25, 0.0, 0.0])
    );
    assert_eq!(
        frame["cells"][1]["position_um"],
        serde_json::json!([6.25, 0.0, 0.0])
    );
    let record: Value =
        serde_json::from_slice(&fs::read(output.join("run.json")).unwrap()).unwrap();
    assert_eq!(
        record["spherical_mechanics"]["solver"],
        "spherical-force-v1"
    );
    assert_eq!(
        record["spherical_mechanics"]["preset"],
        "biodynamo-sphere-v1"
    );
    assert_eq!(
        record["spherical_mechanics"]["coefficients"],
        serde_json::json!({
            "interaction_margin_um": 3.0, "repulsion": 2.0, "attraction": 0.0
        })
    );
    assert_eq!(record["spherical_mechanics"]["coincident_force"], 3.0);
}

/// Run sealed and fixed fields in the same world to check that boundary settings
/// affect initialization, transport, and exported concentrations per field.
#[test]
fn field_boundary_policies_are_applied_per_field() {
    let tmp = tempfile::tempdir().unwrap();
    let model = tmp.path().join("model");
    let run = tmp.path().join("run");
    fs::create_dir(&model).unwrap();
    fs::write(model.join("environment.yaml"), r#"schema_version: 1
bounds_um: [0, 4]
regions:
  - {name: corner, shape: box, min_um: [0, 0, 0], max_um: [0.1, 0.1, 0.1]}
fields:
  - {name: sealed, resolution: 5, diffusion_um2_per_min: 0.125, decay_per_min: 0, boundary_policy: zero_flux}
  - {name: fixed, resolution: 5, diffusion_um2_per_min: 0.125, decay_per_min: 0}
"#).unwrap();
    fs::write(
        model.join("cells.yaml"),
        r#"schema_version: 1
types: [{id: cell, diameter_um: 1}]
populations:
  - {id: founder, cell_type: cell, count: 1, center_um: [2, 2, 2], radius_um: 0}
"#,
    )
    .unwrap();
    let experiment = r#"schema_version: 1
seed: 42
threads: 1
time_step_min: 1
steps: 1
snapshot_interval: 1
capabilities: [mechanics, diffusion]
conditions:
  - id: standard
    fields:
      sealed: {initial_um: 0, regions: [{region: corner, initial_um: 8}]}
      fixed: {initial_um: 0, boundary_um: 10, regions: [{region: corner, initial_um: 8}]}
"#;
    fs::write(model.join("experiment.yaml"), experiment).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .arg("run")
        .arg(&model)
        .arg(&run)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    for (step, sealed_max) in [(0, 8.0), (1, 5.0)] {
        let frame: Value =
            serde_json::from_slice(&fs::read(run.join(format!("results/{step}.json"))).unwrap())
                .unwrap();
        assert_eq!(
            frame["field_ranges_um"]["sealed"],
            serde_json::json!([0.0, sealed_max])
        );
        assert_eq!(
            frame["field_ranges_um"]["fixed"],
            serde_json::json!([0.0, 10.0])
        );
    }
    assert!(run.join("vtk/field-sealed-1.vti").is_file());

    // Check both sides of the cross-document supply contract.
    for (invalid, diagnostic) in [
        (
            experiment.replace(
                "sealed: {initial_um: 0",
                "sealed: {initial_um: 0, boundary_um: 10",
            ),
            "omit for zero_flux",
        ),
        (
            experiment.replace("boundary_um: 10, ", ""),
            "required for fixed_concentration",
        ),
    ] {
        fs::write(model.join("experiment.yaml"), invalid).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .arg("validate")
            .arg(&model)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(diagnostic));
    }
}

/// Run the mixed-radius force and sealed signaling fixture twice through the CLI.
/// Check the receiver's delayed response and the same-build scientific artifacts.
///
/// # Panics
/// Panics if the fixture fails, coupling is lost, or any output differs on replay.
#[test]
fn coupled_force_and_transport_fixture_replays_exactly() {
    let work = tempfile::tempdir().unwrap();
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/engine/coupled-acceptance");
    let first = work.path().join("first");
    let replay = work.path().join("replay");
    for path in [&first, &replay] {
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .arg("run")
            .arg(&model)
            .arg(path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    // The force moves both cells on step one. The receiver starts arrested and
    // recovers after transport delivers the sender's signal.
    let frame = |step| -> Value {
        serde_json::from_slice(&fs::read(first.join(format!("results/{step}.json"))).unwrap())
            .unwrap()
    };
    let initial = frame(0);
    let early = frame(1);
    for index in 0..2 {
        assert_eq!(early["cells"][index]["id"], index + 1);
        assert_ne!(
            early["cells"][index]["position_um"],
            initial["cells"][index]["position_um"]
        );
    }
    assert_eq!(early["cells"][1]["arrested"], true);
    assert_eq!(frame(3)["cells"][1]["arrested"], true);
    assert_eq!(frame(4)["cells"][1]["arrested"], false);
    assert!(frame(8)["cells"][1]["diameter_um"].as_f64().unwrap() > 3.0);

    // Timings describe each invocation and are checked separately from replay bytes.
    for run in [&first, &replay] {
        let report: Value =
            serde_json::from_slice(&fs::read(run.join("timing.json")).unwrap()).unwrap();
        assert_eq!(report["schema_version"], 1);
        assert_eq!(report["completed_steps"], 8);
        assert_eq!(report["exported_snapshots"], 9);
        assert_eq!(report["simulated_time_min"], 4.0);
        for phase in [
            "validation",
            "local_interactions",
            "field_sensing",
            "capacity_check",
            "exchange_and_removal",
            "movement_growth_division",
            "mechanics",
        ] {
            assert!(report["phase_seconds"][phase].as_f64().unwrap() >= 0.0);
        }
        assert_eq!(
            report["field_transport_seconds"],
            report["field_transport_seconds_by_name"]["cue"]
        );
        assert!(report["field_transport_seconds"].as_f64().unwrap() >= 0.0);
        for category in ["setup", "simulation", "snapshot_and_export", "total"] {
            assert!(report["wall_seconds"][category].as_f64().unwrap() >= 0.0);
        }
    }

    // Verify both file sets and bytes. Logs and metadata describe the invocation.
    for directory in ["inputs", "results", "vtk"] {
        let names = |run: &Path| {
            let mut files: Vec<_> = fs::read_dir(run.join(directory))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            files.sort_unstable();
            files
        };
        let files = names(&first);
        assert!(!files.is_empty());
        assert_eq!(files, names(&replay));
        for file in files {
            let relative = Path::new(directory).join(file);
            assert_eq!(
                fs::read(first.join(&relative)).unwrap(),
                fs::read(replay.join(&relative)).unwrap(),
                "{}",
                relative.display()
            );
        }
    }
}

/// Resolve an authored fixed division axis and a chemotaxis-only dependency on
/// the legacy uniform field. The flat gradient gives zero motion, while the
/// explicit division settings determine the exported parent and daughter.
#[test]
fn runs_authored_division_and_resolves_chemotaxis_field() {
    let work = tempfile::tempdir().unwrap();
    let model = work.path().join("model");
    fs::create_dir(&model).unwrap();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/cell-division");
    fs::copy(
        example.join("environment.yaml"),
        model.join("environment.yaml"),
    )
    .unwrap();
    let cells = fs::read_to_string(example.join("cells.yaml")).unwrap().replace(
        "    divide_at_um: 10",
        "    divide_at_um: 8\n    division: {daughter_to_parent_ratio: 3, axis: [2, 0, 0]}\n    chemotaxis: {field: oxygen, movement_um: 1}",
    );
    fs::write(model.join("cells.yaml"), &cells).unwrap();
    let experiment = fs::read_to_string(example.join("experiment.yaml"))
        .unwrap()
        .replace("steps: 120", "steps: 1")
        .replace("snapshot_interval: 2", "snapshot_interval: 1")
        .replace("[mechanics,", "[mechanics, movement,");
    fs::write(
        model.join("experiment.yaml"),
        format!("{experiment}\nspherical_mechanics: {{interaction_margin_um: 0, repulsion: 0, attraction: 0, adherence: 0, max_displacement_um: 1}}\n"),
    ).unwrap();

    let cli = env!("CARGO_BIN_EXE_somasim");
    let run = work.path().join("run");
    let result = Command::new(cli)
        .arg("run")
        .arg(&model)
        .arg(&run)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let frame: Value =
        serde_json::from_slice(&fs::read(run.join("results/1.json")).unwrap()).unwrap();
    let parent = &frame["cells"][0];
    let daughter = &frame["cells"][1];
    assert_eq!(parent["id"], 1);
    assert_eq!(daughter["id"], 2);
    assert!((parent["position_um"][0].as_f64().unwrap() + 0.75).abs() < 1e-12);
    assert!((daughter["position_um"][0].as_f64().unwrap() - 0.25).abs() < 1e-12);

    for (invalid, diagnostic) in [
        (
            cells.replace("field: oxygen", "field: unknown"),
            "chemotaxis.field",
        ),
        (
            cells.replace("ratio: 3", "ratio: 0"),
            "daughter_to_parent_ratio",
        ),
    ] {
        fs::write(model.join("cells.yaml"), invalid).unwrap();
        let result = Command::new(cli)
            .arg("validate")
            .arg(&model)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(diagnostic));
    }
}

/// Exercise field and contact decisions on the same receiver through the
/// authoring boundary. Reuse the fixture with renamed references, an independent
/// field and population, and an override of the bundled mechanics preset.
#[test]
fn contact_and_field_signaling_survive_model_reuse() {
    let work = tempfile::tempdir().unwrap();
    let model = work.path().join("model");
    fs::create_dir(&model).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/engine/coupled-acceptance");
    let cells = fs::read_to_string(fixture.join("cells.yaml"))
        .unwrap()
        .replace(
            "    diameter_um: 2",
            "    diameter_um: 2\n    interaction: {target_type: receiver, radius_um: 8, kill_probability: 0}",
        )
        .replace("arrest_below_um: 0.001", "consume_um_per_min: 0.001, arrest_below_um: 0.001");
    let environment = fs::read_to_string(fixture.join("environment.yaml")).unwrap();
    let experiment = fs::read_to_string(fixture.join("experiment.yaml"))
        .unwrap()
        .replace(
            "field_response, growth",
            "field_response, growth, local_interactions, death",
        );
    let cli = env!("CARGO_BIN_EXE_somasim");
    let write_model = |cells: &str, environment: &str, experiment: &str| {
        fs::write(model.join("cells.yaml"), cells).unwrap();
        fs::write(model.join("environment.yaml"), environment).unwrap();
        fs::write(model.join("experiment.yaml"), experiment).unwrap();
    };
    let run = |name: &str| {
        let directory = work.path().join(name);
        let output = Command::new(cli)
            .arg("run")
            .arg(&model)
            .arg(&directory)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        directory
    };
    let json = |directory: &Path, file: &str| -> Value {
        serde_json::from_slice(&fs::read(directory.join(file)).unwrap()).unwrap()
    };

    // With attack disabled, contact moves the receiver while diffusion later releases arrest.
    write_model(&cells, &environment, &experiment);
    let control = run("control");
    let initial = json(&control, "results/0.json");
    let early = json(&control, "results/1.json");
    assert_ne!(
        initial["cells"][1]["position_um"],
        early["cells"][1]["position_um"]
    );
    assert_eq!(early["cells"][1]["arrested"], true);
    assert_eq!(
        json(&control, "results/3.json")["cells"][1]["arrested"],
        true
    );
    assert_eq!(
        json(&control, "results/4.json")["cells"][1]["arrested"],
        false
    );

    // Make the signal immediately permissive. A guaranteed contact kill must
    // still prevent uptake and growth. The surviving sender continues secreting.
    let permissive = experiment.replace("initial_um: 0", "initial_um: 1");
    write_model(&cells, &environment, &permissive);
    let permissive_control = run("permissive");
    assert_eq!(
        json(&permissive_control, "results/1.json")["cells"][1]["arrested"],
        false
    );
    let lethal = cells.replace("kill_probability: 0", "kill_probability: 1");
    write_model(&lethal, &environment, &permissive);
    let killed = run("killed");
    let killed_frame = json(&killed, "results/1.json");
    assert_eq!(killed_frame["cells"].as_array().unwrap().len(), 1);
    assert_eq!(killed_frame["cells"][0]["id"], 1);
    assert_eq!(killed_frame["field_ranges_um"]["cue"][0], 1.0);
    assert!(killed_frame["field_ranges_um"]["cue"][1].as_f64().unwrap() > 1.0);
    assert!(
        json(&permissive_control, "results/1.json")["field_ranges_um"]["cue"][0]
            .as_f64()
            .unwrap()
            < 1.0
    );

    // Rename type IDs and population names together to exercise both target
    // resolution and output labels. Append unrelated declarations to keep RNG
    // assignment for the original founders fixed.
    let renamed = |input: &str| {
        input
            .replace("sender", "emitter")
            .replace("receiver", "responder")
            .replace("cue", "signal")
    };
    let renamed_cells = format!(
        "{}  - {{id: distant, cell_type: bystander, count: 1, center_um: [0, 6, 6], radius_um: 0}}\n",
        renamed(&cells).replace(
            "populations:",
            "  - {id: bystander, diameter_um: 1}\npopulations:"
        )
    );
    let renamed_environment = format!(
        "{}  - {{name: control_field, resolution: 3, diffusion_um2_per_min: 0, decay_per_min: 0, boundary_policy: zero_flux}}\n",
        renamed(&environment)
    );
    let renamed_experiment = format!(
        "{}      control_field: {{initial_um: 7}}\n",
        renamed(&experiment)
    );
    write_model(&renamed_cells, &renamed_environment, &renamed_experiment);
    let reused = run("reused");
    assert_eq!(
        json(&reused, "run.json")["populations"],
        serde_json::json!(["emitters", "responders", "distant"])
    );
    for step in 0..=8 {
        let file = format!("results/{step}.json");
        let original = json(&control, &file);
        let renamed = json(&reused, &file);
        assert_eq!(
            original["cells"].as_array().unwrap(),
            &renamed["cells"].as_array().unwrap()[..2]
        );
        assert_eq!(
            original["field_ranges_um"]["cue"],
            renamed["field_ranges_um"]["signal"]
        );
        assert_eq!(
            renamed["field_ranges_um"]["control_field"],
            serde_json::json!([7.0, 7.0])
        );
    }

    // Exercise the renamed target with an active attack as well.
    let renamed_lethal = renamed_cells.replace("kill_probability: 0", "kill_probability: 1");
    let renamed_permissive =
        renamed_experiment.replace("signal: {initial_um: 0}", "signal: {initial_um: 1}");
    write_model(&renamed_lethal, &renamed_environment, &renamed_permissive);
    let renamed_killed = json(&run("renamed-kill"), "results/1.json");
    assert_eq!(
        renamed_killed["cells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|cell| cell["id"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![1, 3]
    );
    assert_eq!(
        renamed_killed["field_ranges_um"]["signal"],
        killed_frame["field_ranges_um"]["cue"]
    );

    let overridden =
        renamed_experiment.replace("adherence: 0", "repulsion: 0, attraction: 0, adherence: 0");
    write_model(&renamed_cells, &renamed_environment, &overridden);
    let override_run = run("override");
    let record = json(&override_run, "run.json");
    assert_eq!(
        record["spherical_mechanics"]["preset"],
        "biodynamo-sphere-v1"
    );
    assert_eq!(
        record["spherical_mechanics"]["coefficients"]["repulsion"],
        0.0
    );
    assert_eq!(
        json(&override_run, "results/1.json")["cells"][1]["position_um"],
        initial["cells"][1]["position_um"]
    );

    for (invalid, diagnostic) in [
        (
            renamed_cells.replace("target_type: responder", "target_type: absent"),
            "interaction.target_type",
        ),
        (
            renamed_cells.replace("field: signal", "field: absent"),
            "unknown field",
        ),
        (
            renamed_cells.replace(", radius_um: 8", ""),
            "missing field `radius_um`",
        ),
    ] {
        write_model(&invalid, &renamed_environment, &renamed_experiment);
        let output = Command::new(cli)
            .arg("validate")
            .arg(&model)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(diagnostic),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
