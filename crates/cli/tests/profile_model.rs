//! Profile the same release CLI used for scientific runs.
//!
//! Hyperfine measures repeatability across fresh output directories. A separate
//! flame graph captures a single run so sampling overhead stays outside those
//! measurements. Keep this test opt-in because it needs local profiling tools.

#![cfg(target_os = "linux")]

use anyhow::{Context, Result, ensure};
use std::{env, fs, path::Path, process::Command};

// Probe the same event and stack recording options used by Flamegraph.
const PERF_RECORD_ARGS: [&str; 8] = [
    "record",
    "-e",
    "task-clock:u",
    "-F",
    "997",
    "--call-graph",
    "dwarf",
    // Restrict stack collection too. The event's :u modifier alone can still
    // leave perf requesting kernel callchains.
    "--user-callchains",
];

/// Check that Linux allows the requested recording before running Hyperfine.
///
/// # Parameters
/// - `scratch`: Temporary directory for the probe's perf data.
///
/// # Returns
/// Success when perf can open the event and record a test process.
///
/// # Errors
/// Returns an error if perf cannot start or the recording fails.
fn check_perf(scratch: &Path) -> Result<()> {
    // Respect the same executable override as Flamegraph.
    let perf = env::var_os("PERF").unwrap_or_else(|| "perf".into());
    // Record a short process so permission failures surface before benchmarking.
    let status = Command::new(perf)
        .args(PERF_RECORD_ARGS)
        .arg("-o")
        .arg(scratch.join("probe.perf.data"))
        .args(["--", "true"])
        .status()
        .context("launching perf for the Flamegraph preflight")?;
    ensure!(
        status.success(),
        "perf recording preflight failed ({status}). See the perf troubleshooting steps in docs/verification.md."
    );
    Ok(())
}

/// Benchmark the selected model, then save one profiled simulation and its graph.
/// Use repository-relative or absolute model paths. Leaving the condition unset
/// lets the release CLI select the model's first declared condition.
///
/// # Returns
/// Success when both tools complete and write their reports.
///
/// # Errors
/// Returns an error if output directories cannot be created or a tool fails.
#[test]
#[ignore = "requires Hyperfine, Flamegraph, and Linux perf"]
fn profile_model() -> Result<()> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = match env::var_os("SOMASIM_PROFILE_MODEL") {
        Some(path) => repo.join(path),
        None => repo.join("examples/projects/cell-division/model.soma"),
    };
    // Resolve before starting either tool because their working directories differ.
    let model = model
        .canonicalize()
        .with_context(|| format!("opening Soma model {}", model.display()))?;
    ensure!(
        model.is_file()
            && matches!(
                model.extension().and_then(|ext| ext.to_str()),
                Some("soma" | "somaproj")
            ),
        "expected a .soma or .somaproj model, got {}",
        model.display()
    );
    let condition = env::var_os("SOMASIM_PROFILE_CONDITION").filter(|value| !value.is_empty());
    let binary = env!("CARGO_BIN_EXE_somasim");

    // Keep the perf probe and per-iteration simulations outside the retained report.
    let scratch = tempfile::tempdir()?;
    check_perf(scratch.path())?;

    let runs = repo.join("runs");
    fs::create_dir_all(&runs)?;
    // Keep one directory per invocation so a failed profile leaves its benchmark report.
    let model_name = model
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("model");
    let output = tempfile::Builder::new()
        .prefix(&format!("{model_name}-profile-"))
        .tempdir_in(runs)?
        .keep()
        .canonicalize()?;
    println!("Profiling results will be saved in {}", output.display());

    let benchmark = Command::new("hyperfine")
        .current_dir(scratch.path())
        .env("SOMASIM_PROFILE_BIN", binary)
        .env("SOMASIM_PROFILE_MODEL", &model)
        .env(
            "SOMASIM_PROFILE_CONDITION",
            condition.as_deref().unwrap_or_default(),
        )
        .args(["--warmup", "1", "--runs", "10", "--export-json"])
        .arg(output.join("hyperfine.json"))
        // SomaSim needs a path that does not yet exist, inside a fresh parent.
        .arg(
            r#"set -- run "$SOMASIM_PROFILE_MODEL" "$(mktemp -d ./run-XXXXXX)/run"
if [ -n "$SOMASIM_PROFILE_CONDITION" ]; then
    set -- "$@" --condition "$SOMASIM_PROFILE_CONDITION"
fi
"$SOMASIM_PROFILE_BIN" "$@""#,
        )
        .status()
        .context("launching Hyperfine (hyperfine must be on PATH)")?;
    ensure!(benchmark.success(), "Hyperfine exited with {benchmark}");

    // Sample the user-space CLI without requiring hardware performance counters.
    let mut flamegraph = Command::new("flamegraph");
    flamegraph
        .current_dir(&output)
        .arg("-c")
        .arg(PERF_RECORD_ARGS.join(" "))
        .args([
            "--image-width",
            "10000",
            "-o",
            "flamegraph.svg",
            "--",
            binary,
            "run",
        ])
        .arg(&model)
        .arg("run");
    // Match the benchmark's condition selection and keep it a single argument.
    if let Some(condition) = condition {
        flamegraph.arg("--condition").arg(condition);
    }
    let profile = flamegraph
        .status()
        .context("launching Flamegraph (flamegraph must be on PATH)")?;
    ensure!(profile.success(), "Flamegraph exited with {profile}");
    ensure!(
        output.join("flamegraph.svg").is_file(),
        "missing flamegraph.svg"
    );
    Ok(())
}
