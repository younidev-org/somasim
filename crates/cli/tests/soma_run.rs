//! Check Soma authoring through the same CLI and completed artifacts as YAML.
//! Compare exact bytes when both formats use the same representation.

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

/// Run the founder in both formats and compare the resolved configuration and
/// cell trajectory at every sample. The legacy inert field is omitted from its
/// output, so check Soma's explicit oxygen samples separately.
#[test]
fn founder_soma_matches_legacy_scientific_outputs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = root.join("crates/language/examples/founder.soma");
    let workspace = tempfile::tempdir().unwrap();
    let soma = workspace.path().join("soma");
    let yaml = workspace.path().join("yaml");

    run(&source, &soma);
    run(&root.join("models/cell-division"), &yaml);
    assert_eq!(
        fs::read(soma.join("inputs/model.soma")).unwrap(),
        fs::read(source).unwrap()
    );
    assert_eq!(read_json(&soma, "run.json")["language_version"], 1);
    // Compare the settings written by world construction. These authored type names
    // differ while the seeded population uses the same cell definition.
    let resolved_soma = read_json(&soma, "resolved.json");
    let mut resolved_yaml = read_json(&yaml, "resolved.json");
    assert_eq!(resolved_soma["populations"][0]["cell_type"], "founder");
    assert_eq!(resolved_yaml["populations"][0]["cell_type"], "cell");
    resolved_yaml["populations"][0]["cell_type"] = json!("founder");
    // Normalize only the checked inactive legacy grid flag. Supply and transport
    // values must still match, and Soma exports the uniform oxygen field.
    assert_eq!(resolved_soma["fields"][0]["active"], true);
    assert_eq!(resolved_yaml["fields"][0]["active"], false);
    resolved_yaml["fields"][0]["active"] = json!(true);
    assert_eq!(resolved_soma, resolved_yaml);
    let index = read_json(&yaml, "results/index.json");
    let soma_index = read_json(&soma, "results/index.json");
    let snapshots = index["snapshots"].as_array().unwrap();
    let soma_snapshots = soma_index["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), 61);
    assert_eq!(snapshots.len(), soma_snapshots.len());
    assert_eq!(snapshots.last().unwrap()["total"], 128);
    for (snapshot, soma_snapshot) in snapshots.iter().zip(soma_snapshots) {
        let step = snapshot["step"].as_u64().unwrap();
        // Compare scientific series independently of how the field summary is encoded.
        for key in ["step", "time_min", "total", "counts", "arrested"] {
            assert_eq!(soma_snapshot[key], snapshot[key], "step {step}: {key}");
        }
        let file = format!("results/{step}.json");
        let expected = read_json(&yaml, &file);
        let actual = read_json(&soma, &file);
        for key in ["step", "time_min", "cells"] {
            assert_eq!(actual[key], expected[key], "{file}: {key}");
        }
        assert_eq!(actual["field_ranges_um"]["oxygen"], json!([40.0, 40.0]));
        let file = format!("vtk/cells-{step}.vtp");
        assert_eq!(
            fs::read(soma.join(&file)).unwrap(),
            fs::read(yaml.join(&file)).unwrap()
        );
    }
    assert!(soma.join("vtk/field-oxygen-120.vti").is_file());
}

/// Compare two fields and two populations with YAML using the same positional
/// mechanics. Rename a field and a population to exercise resolved references.
#[test]
fn coupled_soma_matches_yaml_and_resolves_renamed_declarations() {
    let workspace = tempfile::tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = root.join("tests/fixtures/language/coupled.soma");
    let base = root.join("tests/fixtures/engine/coupled-acceptance");
    let named_yaml = workspace.path().join("named");
    fs::create_dir(&named_yaml).unwrap();

    let environment = fs::read_to_string(base.join("environment.yaml")).unwrap();
    fs::write(
        named_yaml.join("environment.yaml"),
        format!("{environment}  - {{name: nutrient, resolution: 5, diffusion_um2_per_min: 0, decay_per_min: 0}}\n"),
    ).unwrap();
    let cells = fs::read_to_string(base.join("cells.yaml")).unwrap();
    fs::write(
        named_yaml.join("cells.yaml"),
        cells.replace(
            "populations:",
            "      - {field: nutrient, consume_um_per_min: 0.1}\npopulations:",
        ),
    )
    .unwrap();
    let experiment = fs::read_to_string(base.join("experiment.yaml")).unwrap();
    fs::write(
        named_yaml.join("experiment.yaml"),
        format!(
            "{}      nutrient: {{initial_um: 20, boundary_um: 20}}\n",
            experiment
                .lines()
                .filter(|line| !line.starts_with("spherical_mechanics:"))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        ),
    )
    .unwrap();

    let soma = workspace.path().join("soma");
    let yaml = workspace.path().join("yaml");
    run(&source, &soma);
    run(&named_yaml, &yaml);
    // Both named-field formats should construct the same world without normalization.
    assert_eq!(
        read_json(&soma, "resolved.json"),
        read_json(&yaml, "resolved.json")
    );
    for folder in ["results", "vtk"] {
        for entry in fs::read_dir(yaml.join(folder)).unwrap() {
            let entry = entry.unwrap();
            let matching = soma.join(folder).join(entry.file_name());
            assert_eq!(
                fs::read(&matching).unwrap(),
                fs::read(entry.path()).unwrap(),
                "{}",
                matching.display()
            );
        }
    }
    assert_eq!(
        read_json(&soma, "results/1.json")["cells"][1]["arrested"],
        true
    );
    let last = read_json(&soma, "results/8.json");
    assert!(last["field_ranges_um"]["cue"][1].as_f64().unwrap() > 0.0);
    assert!(last["field_ranges_um"]["nutrient"][0].as_f64().unwrap() < 20.0);

    let renamed_source = workspace.path().join("renamed.soma");
    fs::write(
        &renamed_source,
        fs::read_to_string(source)
            .unwrap()
            .replace("cue", "signal")
            .replace("receivers", "responders"),
    )
    .unwrap();
    let renamed = workspace.path().join("renamed");
    run(&renamed_source, &renamed);
    let changed = read_json(&renamed, "results/8.json");
    assert_eq!(changed["cells"], last["cells"]);
    assert_eq!(
        changed["field_ranges_um"]["signal"],
        last["field_ranges_um"]["cue"]
    );
    assert_eq!(
        read_json(&renamed, "run.json")["populations"],
        json!(["senders", "responders"])
    );
}

/// Prove that invalid source reaches the CLI as a use-site diagnostic before
/// the runtime publishes an output directory.
#[test]
fn invalid_soma_input_points_to_source_before_creating_a_run() {
    let workspace = tempfile::tempdir().unwrap();
    let model = workspace.path().join("invalid.soma");
    let output = workspace.path().join("run");
    let founder = include_str!("../../language/examples/founder.soma");
    for (source, code, line, excerpt) in [
        (
            founder.replace("8 um", "8 min"),
            "INVALID_UNIT",
            14,
            "Diameter = 8 min",
        ),
        (
            founder.replace("OF founder", "OF missing"),
            "UNKNOWN_REFERENCE",
            18,
            "POPULATION colony OF missing:",
        ),
    ] {
        fs::write(&model, source).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .arg("run")
            .arg(&model)
            .arg(&output)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(!output.exists());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(error.contains(code), "{error}");
        assert!(error.contains(&format!("invalid.soma:{line}:")), "{error}");
        assert!(error.contains(excerpt), "{error}");
    }
}

/// Run through the public binary so the tests use the normal source dispatch.
///
/// # Parameters
/// - `input`: Authored model file or directory.
/// - `output`: New run destination.
///
/// # Panics
/// Panics with CLI diagnostics if the run fails.
fn run(input: &Path, output: &Path) {
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .args(["run", "--condition", "standard"])
        .arg(input)
        .arg(output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

/// Read a published artifact from a completed CLI run.
///
/// # Parameters
/// - `run`: Completed run directory.
/// - `file`: Relative artifact path.
///
/// # Returns
/// The decoded JSON tree for scientific comparison.
///
/// # Panics
/// Panics if the artifact is missing or malformed.
fn read_json(run: &Path, file: &str) -> Value {
    serde_json::from_slice(&fs::read(run.join(file)).unwrap()).unwrap()
}

/// Reject an unstable interval at shared validation and highlight the authored
/// quantity in both CLI paths. The coupled fixture's field grid makes the
/// numerical failure reproducible without starting the engine.
///
/// # Returns
/// Completes when both commands report the expected source location and the
/// run command leaves its output path absent.
///
/// # Panics
/// Panics if either command succeeds, loses the source label, or creates a run.
// Exercise one numerical error that previously only named a YAML property.
#[test]
fn unstable_soma_timestep_highlights_the_authored_value() {
    // Keep the input and destination isolated from other CLI tests.
    let workspace = tempfile::tempdir().unwrap();
    // Use a plain filename so the report can be checked without exposing a machine path.
    let model = workspace.path().join("unstable.soma");
    // Source validation must happen before reserving this output directory.
    let output = workspace.path().join("run");
    // Raise only the time step so the same diffusion and grid settings become unstable.
    let source = include_str!("../../../tests/fixtures/language/coupled.soma")
        // A multibyte character before the experiment exercises byte-based source offsets.
        .replace("# Exercise", "# µm. Exercise")
        // Keep the field coefficients and resolution fixed when changing the interval.
        .replace("TimeStep = 30 s", "TimeStep = 100 min");
    // Preserve the exact file the CLI should cite.
    fs::write(&model, source).unwrap();

    // Both commands must report the same cause through the shared runtime.
    for action in ["validate", "run"] {
        // Use the public binary to exercise diagnostic rendering.
        let mut command = Command::new(env!("CARGO_BIN_EXE_somasim"));
        // Validation and execution accept the same source path.
        command.arg(action).arg(&model);
        // Only execution accepts an output path.
        if action == "run" {
            // Pass the new destination as a positional argument.
            command.arg(&output);
        }
        // Capture stderr so both the source excerpt and its location can be verified.
        let result = command.output().unwrap();
        // An unstable model must never enter engine construction.
        assert!(!result.status.success());
        // Render path failures through the same user-facing CLI diagnostics.
        let error = String::from_utf8_lossy(&result.stderr);
        // Preserve the engine's stable diagnostic identifier.
        assert!(error.contains("UNSTABLE_TRANSPORT"), "{error}");
        // The file name and column locate the first byte of the authored quantity.
        assert!(error.contains("unstable.soma:43:16"), "{error}");
        // A source excerpt makes the value visible without opening the file.
        assert!(error.contains("TimeStep = 100 min"), "{error}");
        // The value has seven characters. The center marker connects the underline to its label.
        assert!(error.contains("^^^|^^^"), "{error}");
        // Ensure the report explains a practical correction.
        assert!(error.contains("Reduce"), "{error}");
    }
    // A failed validation cannot leave a prepared run.
    assert!(!output.exists());
}

/// Report two independent syntax errors from one authoring pass. The empty
/// cell block ends where the experiment starts, so neither diagnostic depends
/// on model lowering.
///
/// # Returns
/// Completes when both CLI commands report both locations in source order.
///
/// # Panics
/// Panics if either input is accepted, a diagnostic is lost, or a run is created.
// Exercise recovery through the normal validation and run commands.
#[test]
fn malformed_soma_reports_both_parser_errors_without_creating_a_run() {
    // Give both commands the same source and isolate their output.
    let workspace = tempfile::tempdir().unwrap();
    // The filename anchors the reported locations.
    let model = workspace.path().join("unfinished.soma");
    // The empty cell block must leave the following experiment available to the parser.
    fs::write(&model, "# µm\nCELL founder:\nEXPERIMENT:\n    TimeStep =\n").unwrap();
    // This path must stay absent if parsing fails.
    let output = workspace.path().join("run");

    // Validate and run must agree about whether the source is usable.
    for action in ["validate", "run"] {
        // Exercise the real CLI so the test sees the displayed diagnostics and exit status.
        let mut command = Command::new(env!("CARGO_BIN_EXE_somasim"));
        // Use the same unfinished model for both commands.
        command.arg(action).arg(&model);
        // Only the run command takes a destination.
        if action == "run" {
            // Supply a valid destination parent so a path error cannot mask a syntax error.
            command.arg(&output);
        }
        // Capture the report before asserting its content.
        let result = command.output().unwrap();
        // Recovery must never permit incomplete source to execute.
        assert!(!result.status.success());
        // Keep the terminal text available in each failure message.
        let stderr = String::from_utf8_lossy(&result.stderr);
        // The earlier report should include the offending header and its source location.
        let empty = stderr
            .find("EMPTY_BLOCK")
            .unwrap_or_else(|| panic!("{stderr}"));
        // The later report should include the incomplete assignment.
        let missing = stderr
            .find("INVALID_PROPERTY")
            .unwrap_or_else(|| panic!("{stderr}"));
        // A recovered parser reports errors in authored order.
        assert!(empty < missing, "{stderr}");
        // Each Miette report includes its own excerpt and location.
        assert!(
            stderr[empty..missing].contains("unfinished.soma:2:1]"),
            "{stderr}"
        );
        assert!(
            stderr[missing..].contains("unfinished.soma:4:5]"),
            "{stderr}"
        );
        assert!(stderr[empty..missing].contains("CELL founder:"), "{stderr}");
        assert!(stderr[missing..].contains("TimeStep ="), "{stderr}");
    }
    // Static diagnostics take precedence over creating a run archive.
    assert!(!output.exists());
}

/// Show which assignment conflicted with an earlier property in the same
/// document. An inserted Unicode comment checks that the source byte offsets
/// still select the intended lines.
///
/// # Returns
/// Completes when the CLI renders both labeled source lines.
///
/// # Panics
/// Panics if validation succeeds or either label is missing.
// Check the end-to-end diagnostic instead of relying on the compact error message.
#[test]
fn duplicate_soma_property_reports_the_first_assignment() {
    // Keep the edited document separate from the bundled founder example.
    let workspace = tempfile::tempdir().unwrap();
    // Give the report a stable display label.
    let model = workspace.path().join("duplicate.soma");
    // Repeat an assigned property after a multibyte comment.
    let source = include_str!("../../language/examples/founder.soma").replace(
        "    Diameter = 8 um",
        "    Diameter = 8 um\n    # µm\n    Diameter = 9 um",
    );
    // Preserve the authored values for the source excerpt.
    fs::write(&model, source).unwrap();
    // Use the normal validation entry point.
    let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
        .arg("validate")
        .arg(&model)
        .output()
        .unwrap();
    // The second assignment cannot override the first.
    assert!(!result.status.success());
    // Keep the full report in assertions so label regressions can be located.
    let stderr = String::from_utf8_lossy(&result.stderr);
    // Look for the stable code independently of renderer punctuation.
    assert!(stderr.contains("DUPLICATE_PROPERTY"), "{stderr}");
    // The second assignment stays the primary location even though its related label is earlier.
    assert!(stderr.contains("duplicate.soma:16:5]"), "{stderr}");
    // The related label should point to the prior assignment.
    assert!(stderr.contains("first assigned here"), "{stderr}");
    // Both source values should be visible in the report.
    assert!(
        stderr.contains("Diameter = 8 um") && stderr.contains("Diameter = 9 um"),
        "{stderr}"
    );
}
