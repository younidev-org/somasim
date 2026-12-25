//! Exercise scientific behavior through the same Soma loader, runtime, and exports as the CLI.

use serde_json::Value;
use somasim_runtime::{ModelInput, Run, RunOptions};
use std::{fs, path::Path, sync::atomic::AtomicBool};
use vtkio::{
    Vtk,
    model::{Attribute, DataSet, IOBuffer, Piece},
};

/// Reopen an off-cadence final frame after extinction. The same saved snapshots drive the
/// viewer, counts CSV, cell collection and field collection, including times with no cells.
///
/// # Panics
/// Panics if an export omits the empty frames, loses the region, or transposes the grid axes.
#[test]
fn exports_extinction_and_x_fastest_field_with_matching_times() {
    let work = tempfile::tempdir().unwrap();
    let output = work.path().join("run");
    let model = include_str!("../../../tests/fixtures/language/export.soma");
    run_soma(model, &output, None);
    let run = Run::open(&output).unwrap();
    let index = run.results().unwrap();
    let csv = fs::read_to_string(output.join("results/counts.csv")).unwrap();
    let resolved: Value =
        serde_json::from_slice(&fs::read(output.join("resolved.json")).unwrap()).unwrap();
    let regions: Value =
        serde_json::from_slice(&fs::read(output.join("vtk/regions.json")).unwrap()).unwrap();
    assert_eq!(regions["length_unit"], resolved["units"]["length"]);
    assert_eq!(regions["regions"], resolved["regions"]);
    assert_eq!(regions["regions"][0]["name"], "pulse");
    let cells = fs::read_to_string(output.join("vtk/cells.pvd")).unwrap();
    let fields = fs::read_to_string(output.join("vtk/field-tracer.pvd")).unwrap();

    assert_eq!(index.snapshots.len(), 3);
    assert_eq!(csv.lines().count(), 4);
    for (row, (summary, (step, time, total))) in
        csv.lines().skip(1).zip(index.snapshots.iter().zip([
            (0, 0.0, 1),
            (2, 2.0 * 0.1, 0),
            (3, 3.0 * 0.1, 0),
        ]))
    {
        let drawn = run.frame(step).unwrap();
        assert_eq!(
            (summary.step, summary.time_min, summary.total),
            (step, time, total)
        );
        assert_eq!((drawn.time_min, drawn.cells.len()), (time, total));
        assert_eq!(summary.counts, [total]);
        assert_eq!(summary.arrested, [0]);
        assert!(row.starts_with(&format!("{step},{time},{total},{total},0,")));
        let cell_name = format!("cells-{step}.vtp");
        let field_name = format!("field-tracer-{step}.vti");
        assert!(cells.contains(&format!(
            r#"timestep="{time}" group="" part="0" file="{cell_name}""#
        )));
        assert!(fields.contains(&format!(
            r#"timestep="{time}" group="" part="0" file="{field_name}""#
        )));
        let mesh = fs::read_to_string(output.join("vtk").join(cell_name)).unwrap();
        assert!(mesh.contains(&format!(r#"NumberOfPoints="{total}""#)));
        assert!(mesh.contains(&format!(r#"NumberOfVerts="{total}""#)));
        let grid_path = output.join("vtk").join(field_name);
        let xml = fs::read_to_string(&grid_path).unwrap();
        assert!(xml.contains(&format!(
            r#"Name="TimeValue" NumberOfTuples="1" format="ascii">{time}</DataArray>"#
        )));
        let DataSet::ImageData {
            extent,
            origin,
            spacing,
            pieces,
            ..
        } = Vtk::import(grid_path).unwrap().data
        else {
            panic!("expected ImageData");
        };
        assert_eq!(extent.into_dims(), [5; 3]);
        assert_eq!(origin, [0.0; 3]);
        assert_eq!(spacing, [1.0; 3]);
        let [Piece::Inline(image)] = pieces.as_slice() else {
            panic!("expected one serial grid piece");
        };
        let [Attribute::DataArray(tracer)] = image.data.point.as_slice() else {
            panic!("expected one field array");
        };
        let IOBuffer::F64(values) = &tracer.data else {
            panic!("expected double-precision concentrations");
        };
        assert_eq!(tracer.name, "tracer_um");
        let peak = values.iter().copied().fold(0.0, f64::max);
        assert_eq!(summary.field_ranges_um["tracer"], [0.0, peak]);
        if step == 0 {
            assert_eq!(drawn.cells[0].id, Some(1));
            assert_eq!(drawn.cells[0].position_um, [2.0; 3]);
            // The initial pulse at (1, 2, 3) fills exactly one node.
            assert_eq!(values[1 + 5 * (2 + 5 * 3)], 8.0);
            assert_eq!(values.iter().sum::<f64>(), 8.0);
        }
    }
}

/// Run the bundled founder model through the Rust runtime and inspect its saved outputs. This
/// exercises the normal source execution path and division timeline.
#[test]
fn runs_the_division_example_without_external_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("division");
    let model = include_str!("../../../examples/projects/cell-division/model.soma");
    run_soma(model, output.as_ref(), None);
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
    let model = include_str!("../../../tests/fixtures/engine/tumor-spheroid/model.soma");
    run_soma(model, output.as_ref(), Some("reduced"));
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
    let model = include_str!("../../../tests/fixtures/engine/oxygen-spheroid/model.soma");
    for (condition, supply) in [("normal", 40.0), ("reduced", 8.0)] {
        let output = tmp.path().join(condition);
        run_soma(model, output.as_ref(), Some(condition));
        let index: Value =
            serde_json::from_slice(&fs::read(output.join("results/index.json")).unwrap()).unwrap();
        let snapshots = index["snapshots"].as_array().unwrap();
        assert_eq!(snapshots.len(), 7);
        assert_eq!(snapshots[0]["total"], 12);
        assert_eq!(
            snapshots[0]["field_ranges_um"]["oxygen"],
            serde_json::json!([supply, supply])
        );
        let last = &snapshots[6];
        assert!(last["field_ranges_um"]["oxygen"][0].as_f64().unwrap() < supply);
        assert_eq!(last["field_ranges_um"]["oxygen"][1], supply);
        if condition == "normal" {
            assert!(last["total"].as_u64().unwrap() > 12);
            assert_eq!(last["arrested"], serde_json::json!([0]));
        } else {
            assert_eq!(last["total"], 12);
            assert_eq!(last["arrested"], serde_json::json!([12]));
        }
        assert!(output.join("vtk/field-oxygen.pvd").is_file());
        assert!(output.join("vtk/field-oxygen-30.vti").is_file());
    }
}

/// Execute the same model twice with a final step outside the sampling interval. Compare
/// artifacts and require both step zero and the final step in the timeline.
#[test]
fn records_initial_and_off_interval_final_frames_reproducibly() {
    let tmp = tempfile::tempdir().unwrap();
    let model = include_str!("../../../examples/projects/cell-division/model.soma")
        .replace("Steps = 120", "Steps = 21");
    let first = tmp.path().join("first");
    let second = tmp.path().join("second");
    for output in [&first, &second] {
        run_soma(&model, output, None);
    }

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

/// Run the two-field signaling fixture through the runtime. The saved frames show when the
/// receiver first responds and that the other field still has its own update rules.
#[test]
fn named_fields_deliver_a_signal_on_the_next_step() {
    let tmp = tempfile::tempdir().unwrap();
    let output = tmp.path().join("run");
    let model = include_str!("../../../tests/fixtures/language/signaling.soma");
    run_soma(model, output.as_ref(), None);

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
    let model = include_str!("../../../tests/fixtures/language/regional-fields.soma");
    for (condition, expected_max, expected_arrest) in [
        ("supplied", [2.0, 4.0, 6.0], 0),
        ("unsupplied", [2.0, 2.0, 2.0], 1),
    ] {
        let output = tmp.path().join(condition);
        run_soma(model, output.as_ref(), Some(condition));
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
    let model = include_str!("../../../tests/fixtures/engine/renal-tumor/model.soma");
    for (condition, near_arrested) in [("supplied", false), ("unsupplied", true)] {
        let output = tmp.path().join(condition);
        run_soma(model, output.as_ref(), Some(condition));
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
    let source = include_str!("../../../tests/fixtures/language/signaling.soma")
        .replace("Secrete = 2 uM/min", "Secrete = 0.001 fmol/min")
        .replace("Consume = 1 uM/min", "Consume = 0.001 fmol/min")
        .replace("Decay = 0.5 1/min", "Decay = 0 1/min");

    for (resolution, volume_um3, cue_max, nutrient_min) in
        [(5, 1000.0, 1.0, 9.0), (9, 125.0, 8.0, 2.0)]
    {
        let model = source.replace("Resolution = 5", &format!("Resolution = {resolution}"));
        let output = tmp.path().join(format!("run-{resolution}"));
        run_soma(&model, &output, None);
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

/// Run sealed and fixed fields in the same world to check that boundary settings
/// affect initialization, transport, and exported concentrations per field.
#[test]
fn field_boundary_policies_are_applied_per_field() {
    let tmp = tempfile::tempdir().unwrap();
    let model = include_str!("../../../tests/fixtures/language/boundary-policies.soma");
    let run = tmp.path().join("run");
    run_soma(model, run.as_ref(), None);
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

    // Check both sides of the authored supply contract.
    let sealed = model.replace(
        "For sealed:\n        Initial = 0 uM",
        "For sealed:\n        Initial = 0 uM\n        Boundary = 10 uM",
    );
    let fixed = model.replace("        Boundary = 10 uM\n", "");
    rejects_soma(&sealed, "Boundary");
    rejects_soma(&fixed, "Boundary");
}

/// Run the coupled field and population model twice through the runtime.
/// Check the receiver's delayed response and the same-build scientific artifacts.
///
/// # Panics
/// Panics if the fixture fails, coupling is lost, or any output differs on replay.
#[test]
fn coupled_soma_replays_exactly() {
    let work = tempfile::tempdir().unwrap();
    let model = include_str!("../../../tests/fixtures/language/coupled.soma");
    let first = work.path().join("first");
    let replay = work.path().join("replay");
    for path in [&first, &replay] {
        run_soma(model, path.as_ref(), None);
    }

    // The receiver starts arrested and responds after transport delivers the signal.
    let frame = |step| -> Value {
        serde_json::from_slice(&fs::read(first.join(format!("results/{step}.json"))).unwrap())
            .unwrap()
    };
    assert_eq!(frame(1)["cells"][1]["id"], 2);
    assert_eq!(frame(1)["cells"][1]["arrested"], true);
    assert_eq!(frame(8)["cells"][1]["arrested"], false);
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
        for field in ["cue", "nutrient"] {
            assert!(
                report["field_transport_seconds_by_name"][field]
                    .as_f64()
                    .unwrap()
                    >= 0.0
            );
        }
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

/// A flat gradient adds no motion to an authored division along a fixed axis.
#[test]
fn runs_authored_division_and_resolves_chemotaxis_field() {
    let work = tempfile::tempdir().unwrap();
    let model = include_str!("../../../examples/projects/cell-division/model.soma")
        .replace(
            "DivideAt = 10 um",
            "DivideAt = 8 um\n    Division:\n        DaughterToParentRatio = 3\n        Axis = [2, 0, 0]\n    Chemotaxis:\n        Field = oxygen\n        MovementPerStep = 1 um",
        )
        .replace("Steps = 120", "Steps = 1")
        .replace("SnapshotInterval = 2", "SnapshotInterval = 1");

    let run = work.path().join("run");
    run_soma(&model, &run, None);
    let frame: Value =
        serde_json::from_slice(&fs::read(run.join("results/1.json")).unwrap()).unwrap();
    let parent = &frame["cells"][0];
    let daughter = &frame["cells"][1];
    assert_eq!(parent["id"], 1);
    assert_eq!(daughter["id"], 2);
    assert!(parent["position_um"][0].as_f64().unwrap() < 0.0);
    assert!(daughter["position_um"][0].as_f64().unwrap() > 0.0);
    for cell in [parent, daughter] {
        assert_eq!(cell["position_um"][1], 0.0);
        assert_eq!(cell["position_um"][2], 0.0);
    }
    let diameter = |cell: &Value| cell["diameter_um"].as_f64().unwrap();
    assert!((diameter(daughter).powi(3) / diameter(parent).powi(3) - 3.0).abs() < 1e-12);

    rejects_soma(
        &model.replace("Field = oxygen", "Field = unknown"),
        "unknown field",
    );
    rejects_soma(
        &model.replace("DaughterToParentRatio = 3", "DaughterToParentRatio = 0"),
        "daughter_to_parent_ratio",
    );
}

/// Exercise contact and signaling against the same receiver, including when attack wins
/// over field uptake. Renaming references and adding unrelated declarations preserves the
/// original agents' trajectories and field values.
#[test]
fn contact_and_field_signaling_survive_model_reuse() {
    let work = tempfile::tempdir().unwrap();
    let model = include_str!("../../../tests/fixtures/language/coupled.soma")
        .replace(
            "CELL receiver:",
            "    Interaction:\n        TargetType = receiver\n        Radius = 8 um\n        KillProbability = 0\n\nCELL receiver:",
        )
        .replace("ArrestBelow = 0.001 uM", "ArrestBelow = 0.001 uM\n        Consume = 0.001 uM/min");
    let run = |source: &str, name: &str| {
        let directory = work.path().join(name);
        run_soma(source, &directory, None);
        directory
    };
    let frame = |directory: &Path, step: u32| -> Value {
        serde_json::from_slice(&fs::read(directory.join(format!("results/{step}.json"))).unwrap())
            .unwrap()
    };

    let control = run(&model, "control");
    assert_eq!(frame(&control, 1)["cells"][1]["arrested"], true);
    assert_eq!(frame(&control, 8)["cells"][1]["arrested"], false);

    // A permissive cue would enable the receiver. Contact removal must still prevent uptake.
    let permissive = model.replace("Initial = 0 uM", "Initial = 1 uM");
    let surviving = frame(&run(&permissive, "permissive"), 1);
    assert_eq!(surviving["cells"][1]["arrested"], false);
    assert!(surviving["field_ranges_um"]["cue"][0].as_f64().unwrap() < 1.0);
    let lethal = permissive.replace("KillProbability = 0", "KillProbability = 1");
    let killed = frame(&run(&lethal, "killed"), 1);
    assert_eq!(killed["cells"].as_array().unwrap().len(), 1);
    assert_eq!(killed["cells"][0]["id"], 1);
    assert_eq!(killed["field_ranges_um"]["cue"][0], 1.0);
    assert!(killed["field_ranges_um"]["cue"][1].as_f64().unwrap() > 1.0);

    let rename = |source: &str| {
        source
            .replace("sender", "emitter")
            .replace("receiver", "responder")
            .replace("cue", "signal")
    };
    let extend = |source: &str| {
        rename(source)
            .replace(
                "CELL emitter:",
                "    Field control_field:\n        Resolution = 3\n        Diffusion = 0 um2/min\n        Decay = 0 1/min\n        Boundary = @ZeroFlux\n\nCELL emitter:",
            )
            .replace(
                "EXPERIMENT:",
                "CELL bystander:\n    Diameter = 1 um\n\nPOPULATION distant OF bystander:\n    Count = 1\n    Center = [0, 6, 6] um\n    Radius = 0 um\n\nEXPERIMENT:",
            )
            .replace(
                "MEASUREMENTS:",
                "    For control_field:\n        Initial = 7 uM\n\nMEASUREMENTS:",
            )
    };
    let renamed = extend(&model);
    let reused = run(&renamed, "reused");
    assert_eq!(
        Run::open(&reused).unwrap().record().unwrap().populations,
        ["emitters", "responders", "distant"]
    );
    for step in 0..=8 {
        let original = frame(&control, step);
        let changed = frame(&reused, step);
        assert_eq!(
            original["cells"].as_array().unwrap(),
            &changed["cells"].as_array().unwrap()[..2]
        );
        assert_eq!(
            original["field_ranges_um"]["cue"],
            changed["field_ranges_um"]["signal"]
        );
        assert_eq!(
            changed["field_ranges_um"]["control_field"],
            serde_json::json!([7.0, 7.0])
        );
    }
    let renamed_kill = frame(&run(&extend(&lethal), "renamed-kill"), 1);
    assert_eq!(renamed_kill["cells"].as_array().unwrap().len(), 2);
    assert_eq!(killed["cells"][0], renamed_kill["cells"][0]);
    assert_eq!(renamed_kill["cells"][1]["id"], 3);
    assert_eq!(
        killed["field_ranges_um"]["cue"],
        renamed_kill["field_ranges_um"]["signal"]
    );

    for (invalid, diagnostic) in [
        (
            renamed.replace("TargetType = responder", "TargetType = absent"),
            "unknown cell type",
        ),
        (
            renamed.replacen("FieldRule signal", "FieldRule absent", 1),
            "unknown field",
        ),
        (renamed.replace("        Radius = 8 um\n", ""), "Radius"),
    ] {
        rejects_soma(&invalid, diagnostic);
    }
}

/// Run authored source through validation, archiving, and execution.
///
/// # Parameters
/// - `source`: Complete Soma model to archive as the run input.
/// - `output`: Fresh run directory.
/// - `condition`: Named condition or omission to select the first one.
fn run_soma(source: &str, output: &Path, condition: Option<&str>) {
    Run::prepare_input(output, &model_input(source), condition)
        .unwrap()
        .execute(&AtomicBool::new(false))
        .unwrap();
}

/// Check that invalid source produces the expected author-facing diagnostic.
fn rejects_soma(source: &str, expected: &str) {
    let error = model_input(source).validate().unwrap_err();
    assert!(format!("{error:#}").contains(expected), "{error:#}");
}

/// Give inline source variants a stable display name for parser diagnostics.
fn model_input(source: &str) -> ModelInput {
    ModelInput {
        source: source.into(),
        label: "fixture.soma".into(),
    }
}

/// Check authored counts and field means against known positions and grid values.
#[test]
fn samples_authored_measurements_at_export_times() {
    let work = tempfile::tempdir().unwrap();
    let output = work.path().join("measurements");
    let model = include_str!("../../../tests/fixtures/language/export.soma");
    let source = format!(
        "{model}\nMEASUREMENTS:\n    Count colony In Environment\n    Count colony In pulse\n    Mean tracer In pulse\n"
    );
    run_soma(&source, &output, None);
    let index: Value =
        serde_json::from_slice(&fs::read(output.join("results/index.json")).unwrap()).unwrap();
    assert_eq!(
        index["measurements"],
        serde_json::json!([
            {"label": "Count colony In Environment", "unit": "cells"},
            {"label": "Count colony In pulse", "unit": "cells"},
            {"label": "Mean tracer In pulse", "unit": "µM"}
        ])
    );
    assert_eq!(
        index["snapshots"][0]["measurements"],
        serde_json::json!([1.0, 0.0, 8.0])
    );
    assert_eq!(index["snapshots"][2]["measurements"][0].as_f64(), Some(0.0));
}

/// Exercise typed state, transactional exchange, stochastic release and nested live identities.
#[test]
fn authored_rules_and_measurements_share_completed_state() {
    let work = tempfile::tempdir().unwrap();
    let first = work.path().join("first");
    let replay = work.path().join("replay");
    let model = include_str!("../../../tests/fixtures/language/measurements.soma");
    run_soma(model, &first, None);
    run_soma(model, &replay, None);

    let run = Run::open(&first).unwrap();
    let index = run.results().unwrap();
    let samples: Vec<_> = index
        .snapshots
        .iter()
        .map(|sample| &sample.measurements)
        .collect();
    assert_eq!(
        samples[0],
        &[
            Some(1.0),
            Some(20.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
            None
        ]
    );
    assert_eq!(
        samples[1],
        &[
            Some(1.0),
            Some(16.0),
            Some(1.0),
            Some(1.0),
            Some(0.0),
            Some(0.0),
            None
        ]
    );
    assert_eq!(&samples[2][3..6], &[Some(0.0), Some(0.0), Some(1.0)]);
    assert_eq!(&samples[3][3..6], &[Some(0.0), Some(1.0), Some(1.0)]);
    let before_release = run.frame(1).unwrap();
    assert_eq!(before_release.cells.len(), 1);
    assert_eq!(before_release.agents[1].container, Some(1));
    assert_eq!(before_release.agents[0].state["store"], 0.004);
    let after_release = run.frame(3).unwrap();
    assert_eq!(after_release.cells.len(), 2);
    assert_eq!(after_release.agents[1].id, 2);
    assert_eq!(after_release.agents[2].container, Some(2));

    for path in [
        "results/index.json",
        "results/3.json",
        "vtk/cells-3.vtp",
        "vtk/field-cue-3.vti",
    ] {
        assert_eq!(
            fs::read(first.join(path)).unwrap(),
            fs::read(replay.join(path)).unwrap(),
            "{path}"
        );
    }
}

/// Sub-resolution field debits must not create persistent intracellular amounts.
#[test]
fn uptake_credits_only_the_amount_removed_from_the_grid() {
    let work = tempfile::tempdir().unwrap();
    let output = work.path().join("tiny-debit");
    let source = include_str!("../../../tests/fixtures/language/measurements.soma")
        .replace("0.004 fmol", "1e-30 fmol");
    run_soma(&source, &output, None);
    let run = Run::open(&output).unwrap();
    assert_eq!(
        run.results().unwrap().snapshots[1].measurements[1],
        Some(20.0)
    );
    assert_eq!(run.frame(1).unwrap().agents[0].state["store"], 0.0);
}

/// Parent events are delayed one step and amount-valued stores split at division.
#[test]
fn division_splits_stores_and_delivers_one_deferred_event() {
    let work = tempfile::tempdir().unwrap();
    let output = work.path().join("division");
    let source = include_str!("../../../examples/projects/cell-division/model.soma")
        .replace("Growth = 16", "Growth = 130")
        .replace("Steps = 120", "Steps = 3")
        .replace("SnapshotInterval = 2", "SnapshotInterval = 1")
        .replace("    DivideAt = 10 um", concat!(
            "    DivideAt = 10 um\n",
            "    State:\n        reserve = 10 fmol\n        divided = false\n",
            "    Rule flag_division:\n        On Division:\n            Set State(divided) = true",
        ))
        .replace("    Count colony In Environment", concat!(
            "    Count colony In Environment Where State(divided)\n",
            "    Count founder In Environment Where Age >= 1 min",
        ));
    run_soma(&source, &output, None);
    let run = Run::open(&output).unwrap();
    let division = run.frame(2).unwrap();
    assert_eq!(division.cells.len(), 2);
    for (index, agent) in division.agents.iter().enumerate() {
        assert_eq!(agent.id, index as u64 + 1);
        assert_eq!(agent.state["reserve"], 5.0);
        assert_eq!(agent.state["divided"], false);
    }
    let result = run.results().unwrap();
    assert_eq!(result.snapshots[2].measurements, [Some(0.0), Some(1.0)]);
    assert_eq!(result.snapshots[3].measurements, [Some(1.0), Some(2.0)]);
}

/// Rupture removes the host and releases its direct contents with stable IDs.
#[test]
fn rupture_preserves_released_identity_and_nested_contents() {
    let work = tempfile::tempdir().unwrap();
    let output = work.path().join("ruptured");
    let source = include_str!("../../../tests/fixtures/language/measurements.soma")
        .replace("Release target", "Rupture");
    run_soma(&source, &output, None);
    let run = Run::open(&output).unwrap();
    let result = run.frame(3).unwrap();
    assert_eq!(result.cells.len(), 1);
    assert_eq!(result.cells[0].id, Some(2));
    assert_eq!(result.agents[0].container, None);
    assert_eq!(result.agents[1].container, Some(2));
    assert_eq!(
        run.results().unwrap().snapshots[3].measurements[0],
        Some(0.0)
    );
}

/// Check the report's eight arms keep a matched seed and only move the selected cohorts.
#[test]
fn assignment_2_conditions_preserve_matching_founders() {
    let source = include_str!("../../../examples/projects/assignment-2/model.soma");
    let input = model_input(source);
    let baseline = input.preview(Some("baseline_untreated")).unwrap();
    assert_eq!(baseline.cells.len(), 760);
    for (layout, moved) in [
        ("baseline", Vec::new()),
        ("cd8_exclusion", vec!["cd8_cells"]),
        ("tam_clustering", vec!["protumor_tams"]),
        (
            "caf_clustering",
            vec!["cafs_east", "cafs_west", "cafs_north", "cafs_south"],
        ),
    ] {
        let untreated = input.preview(Some(&format!("{layout}_untreated"))).unwrap();
        let blockade = input.preview(Some(&format!("{layout}_blockade"))).unwrap();
        assert_eq!(untreated.cells.len(), 760);
        assert_eq!(blockade.cells.len(), 760);
        for ((before, after), treated) in baseline
            .cells
            .iter()
            .zip(&untreated.cells)
            .zip(&blockade.cells)
        {
            let group = &baseline.populations[before.population];
            assert_eq!(before.id, after.id);
            assert_eq!(after.id, treated.id);
            assert_eq!(after.position_um, treated.position_um);
            assert_eq!(
                before.position_um != after.position_um,
                moved.contains(&group.as_str())
            );
        }
    }
    rejects_soma(
        &source.replace("SeedPopulation cd8_cells:", "SeedPopulation missing:"),
        "unknown seed population missing",
    );
    // Target the override independently of how deeply its factor is indented.
    let (before, placement) = source.split_once("SeedPopulation cd8_cells:").unwrap();
    let invalid = placement.replacen("[-46, 0, 0]", "[150, 0, 0]", 1);
    assert_ne!(placement, invalid);
    rejects_soma(
        &format!("{before}SeedPopulation cd8_cells:{invalid}"),
        "the seeded sphere plus cell radius must fit",
    );
}

/// Exercise both worker kernels before and after division, then compare complete scientific exports.
#[test]
fn parallel_coupled_runs_are_byte_identical() {
    let work = tempfile::tempdir().unwrap();
    let source = include_str!("../../../tests/fixtures/engine/tumor-lung/model.soma")
        .replace("Count = 24", "Count = 160")
        .replace("Resolution = 17", "Resolution = 25")
        .replace("CELL tumor:", "CELL tumor:\n    State:\n        sensed = 0 uM\n    Rule sense:\n        Set State(sensed) = Field(oxygen)")
        .replace(
            "        Diffusion = 1 um2/min",
            "        Diffusion = 2 um2/min",
        )
        .replace(
            "CONDITION supplied:",
            r#"    SphericalMechanics:
        InteractionMargin = 1.5 um
        MaxDisplacement = 0.25 um

CONDITION supplied:"#,
        );
    let input = model_input(&source);
    let reference = work.path().join("reference");
    for (index, workers) in [1, 2, 2, 4, 4].into_iter().enumerate() {
        let path = if index == 0 {
            reference.clone()
        } else {
            work.path().join(format!("trial-{index}"))
        };
        let run = Run::prepare_with(
            &path,
            &input,
            Some("supplied"),
            RunOptions {
                threads: Some(somasim_runtime::WorkerRequest::Count(workers)),
                seed: None,
            },
        )
        .unwrap();
        run.execute(&AtomicBool::new(false)).unwrap();
        let budget = run.record().unwrap().execution.unwrap();
        assert_eq!(budget.requested_threads, workers);
        assert!((1..=workers).contains(&budget.effective_threads));
        if index != 0 {
            for folder in ["results", "vtk"] {
                let reference_files = fs::read_dir(reference.join(folder)).unwrap();
                assert_eq!(
                    reference_files.count(),
                    fs::read_dir(path.join(folder)).unwrap().count()
                );
                for file in fs::read_dir(reference.join(folder)).unwrap() {
                    let file = file.unwrap();
                    assert_eq!(
                        fs::read(file.path()).unwrap(),
                        fs::read(path.join(folder).join(file.file_name())).unwrap(),
                        "mismatch in {:?}",
                        file.file_name()
                    );
                }
            }
        }
    }
}

/// A factor override changes the observed control and the completed enum state.
/// The resolved archive exposes the same setting used by the rule.
#[test]
fn condition_controls_drive_named_state_measurements() {
    let source = r#"
CONTROLS:
    trigger = 0

ENUM phase = [resting, active]

ENVIRONMENT:
    Bounds = [-10, 10] um
    Region chamber = Box:
        Min = [-4, -4, -4] um
        Max = [4, 4, 4] um
    RegionGroup chambers = [chamber]
    Field tracer:
        Resolution = 5
        Diffusion = 0 um2/min
        Decay = 0 1/min
        Boundary = @ZeroFlux

CELL sample:
    Diameter = 2 um
    State:
        phase = phase.resting
    Rule activate:
        When control.trigger == 1:
            self.phase = phase.active

POPULATION colony OF sample:
    Count = 1
    Radius = 0 um
    Center = [0, 0, 0] um

EXPERIMENT:
    Seed = 1
    TimeStep = 1 min
    Steps = 1
    SnapshotInterval = 1
    Combine = dose

CONDITION base:
    Initial:
        tracer = 0 uM
    For tracer:
        In chambers:
            Source = 1 uM/min

FACTOR dose:
    untreated:
        Default
    treated:
        Control trigger = 1

MEASUREMENTS:
    active_cells = Count colony In Environment Where self.phase == phase.active
    tracer_level = Mean tracer In chamber
"#;
    let work = tempfile::tempdir().unwrap();
    for (condition, active) in [("untreated", 0.0), ("treated", 1.0)] {
        let output = work.path().join(condition);
        run_soma(source, &output, Some(condition));
        let results = Run::open(&output).unwrap().results().unwrap();
        assert_eq!(results.measurements[0].label, "active_cells");
        assert_eq!(results.snapshots[0].measurements[0], Some(0.0));
        assert_eq!(results.snapshots[1].measurements, [Some(active), Some(1.0)]);
        let resolved: Value =
            serde_json::from_slice(&fs::read(output.join("resolved.json")).unwrap()).unwrap();
        assert_eq!(resolved["controls"]["trigger"].as_f64(), Some(active));
    }

    rejects_soma(
        &source.replace("Control trigger = 1", "Control wrong = 1"),
        "unknown control wrong",
    );
    rejects_soma(
        &source.replace("Control trigger = 1", "Control trigger = 1 min"),
        "incompatible units",
    );
    rejects_soma(
        &source.replace("self.phase = phase.active", "self.phase = 1"),
        "expected Enum",
    );
    rejects_soma(
        &source.replace(
            "RegionGroup chambers = [chamber]",
            "RegionGroup chambers = [missing]",
        ),
        "unknown region missing",
    );
    rejects_soma(
        &source.replace("tracer_level = Mean", "active_cells = Mean"),
        "active_cells already declared",
    );
}
