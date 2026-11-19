//! Check Soma authoring diagnostics through the public CLI.

use std::{fs, process::Command};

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

/// Reject retired source formats before reserving a run directory.
#[test]
fn yaml_files_and_model_directories_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("model.yaml");
    fs::write(
        &source,
        include_str!("../../language/examples/founder.soma"),
    )
    .unwrap();
    let dest = temp.path().join("run");
    for input in [source.as_path(), temp.path()] {
        let result = Command::new(env!("CARGO_BIN_EXE_somasim"))
            .arg("run")
            .arg(input)
            .arg(&dest)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr)
                .contains("expected a .soma source file or .somaproj project archive")
        );
        assert!(!dest.exists());
    }
}
