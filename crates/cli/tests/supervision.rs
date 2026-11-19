//! Exercise run supervision and compatibility through the production runtime.

use serde_json::Value;
use somasim_runtime::{ModelInput, Run};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

/// A repeated run command must leave the original record and exports intact.
///
/// # Panics
/// Panics if either invocation produces an unexpected exit code or modifies the original run.
#[test]
fn duplicate_output_preserves_completed_run() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("run");
    let model = workspace.path().join("founder.soma");
    fs::write(&model, include_str!("../../language/examples/founder.soma")).unwrap();
    let attempt = || cli().arg("run").arg(&model).arg(&path).output().unwrap();
    assert!(attempt().status.success());

    // Preserve representative artifacts from each stage of the original run.
    let artifacts = [
        "run.json",
        "inputs/model.soma",
        "results/index.json",
        "vtk/cells.pvd",
    ];
    let before = artifacts.map(|file| fs::read(path.join(file)).unwrap());
    let duplicate = attempt();
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("creating run"));
    let after = artifacts.map(|file| fs::read(path.join(file)).unwrap());
    assert_eq!(before, after);
}

/// Inspect a failed run using the public CLI even if execution never opened its log.
///
/// # Panics
/// Panics if inspection loses the archived diagnostic, fails without a log, or exposes results.
#[test]
fn inspect_reports_a_failure_after_preparation_without_a_log() {
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("run");
    let input = ModelInput {
        source: include_str!("../../language/examples/founder.soma").into(),
        label: "founder.soma".into(),
    };
    let run = Run::prepare_input(&path, &input, None).unwrap();
    // Simulate source damage after preparation, before the engine can open the progress log.
    let damaged = input.source.replace("Diameter = 8 um", "Diameter = 8 min");
    fs::write(path.join("inputs/model.soma"), damaged).unwrap();
    fs::remove_file(path.join("run.log")).unwrap();
    let error = run.execute(&AtomicBool::new(false)).unwrap_err();
    assert!(error.to_string().contains("INVALID_UNIT"));

    let inspected = cli()
        .arg("inspect")
        .arg(&path)
        .arg("--logs")
        .output()
        .unwrap();
    assert!(
        inspected.status.success(),
        "{}",
        String::from_utf8_lossy(&inspected.stderr)
    );
    let record: Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert_eq!(record["status"], "failed");
    assert_eq!(record["condition"], "standard");
    assert_eq!(record["engine_version"], record["expected_engine_version"]);
    assert!(record["error"].as_str().unwrap().contains("[INVALID_UNIT]"));
    assert!(record["error"].as_str().unwrap().contains("model.soma:14:"));
    assert!(inspected.stderr.is_empty());
    assert!(run.results().is_err());
}

/// A record from before Soma source versioning remains inspectable. Reject starting it
/// before reserving a lock or changing its recorded status.
#[test]
fn historical_rust_run_is_inspectable_and_read_only() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("run");
    let input = ModelInput {
        source: include_str!("../../language/examples/founder.soma").into(),
        label: "founder.soma".into(),
    };
    Run::prepare_input(&path, &input, None).unwrap();
    let mut legacy = record(&path).unwrap();
    legacy.as_object_mut().unwrap().remove("language_version");
    let unchanged = serde_json::to_vec(&legacy).unwrap();
    let metadata = path.join("run.json");
    fs::write(&metadata, &unchanged).unwrap();

    assert!(cli().arg("inspect").arg(&path).status().unwrap().success());
    let run = Run::open(&path).unwrap();
    let error = run.execute(&AtomicBool::new(false)).unwrap_err();
    assert!(error.to_string().contains("historical run is read-only"));
    assert_eq!(fs::read(metadata).unwrap(), unchanged);
    assert!(!path.join(".lock").exists());
}

/// Construct a command using Cargo’s compiled CLI path. This lets the supervision test spawn
/// the exact binary under test regardless of the current working directory.
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_somasim"))
}

/// Try to read the run record while the process is starting. Return an optional value for
/// polling because the run directory or record can be absent before preparation completes.
fn record(run: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(run.join("run.json")).ok()?).ok()
}

/// Wait for an active run, then issue a stop request from a separate CLI process. Check the
/// worker and persisted status to exercise cooperative cancellation across processes.
#[test]
fn stop_cancels_a_running_simulation() {
    let tmp = tempfile::tempdir().unwrap();
    let run = tmp.path().join("run");
    let model = tmp.path().join("model.soma");
    let source = include_str!("../../language/examples/founder.soma")
        .replace("Growth = 16 um3/min", "Growth = 0 um3/min")
        .replace("    DivideAt = 10 um\n", "")
        .replace("Steps = 120", "Steps = 100000000")
        .replace("SnapshotInterval = 2", "SnapshotInterval = 100000000");
    fs::write(&model, source).unwrap();
    let mut child = cli()
        .arg("run")
        .arg(model)
        .arg(&run)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !record(&run).is_some_and(|record| record["status"] == "running")
        && start.elapsed() < Duration::from_secs(5)
    {
        thread::sleep(Duration::from_millis(10));
    }
    let stop = cli().arg("stop").arg(&run).output().unwrap();
    if !stop.status.success() {
        let _ = child.kill();
    }
    let status = child.wait().unwrap();
    assert!(
        stop.status.success(),
        "{}",
        String::from_utf8_lossy(&stop.stderr)
    );
    assert!(!status.success());
    // Inspect the same persisted terminal state a caller receives after cancelling.
    let inspected = cli()
        .arg("inspect")
        .arg(&run)
        .arg("--logs")
        .output()
        .unwrap();
    assert!(inspected.status.success());
    let terminal: Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert_eq!(terminal["status"], "cancelled");
    assert!(terminal["error"].is_null());
    assert_eq!(
        terminal["engine_version"],
        terminal["expected_engine_version"]
    );
    let run = Run::open(&run).unwrap();
    let timing: Value = serde_json::from_str(&run.timing_report().unwrap().unwrap()).unwrap();
    assert!(timing["completed_steps"].as_u64().unwrap() < 100_000_000);
    assert!(run.results().is_err());
}
