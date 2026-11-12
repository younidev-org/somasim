//! Exercises cancellation through the CLI and the persistent run record.

use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_somasim"))
}

fn record(run: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(run.join("run.json")).ok()?).ok()
}

#[test]
fn stop_cancels_a_running_simulation() {
    let tmp = tempfile::tempdir().unwrap();
    let run = tmp.path().join("run");
    let model = tmp.path().join("model");
    fs::create_dir(&model).unwrap();
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/cell-division");
    fs::copy(
        input.join("environment.yaml"),
        model.join("environment.yaml"),
    )
    .unwrap();
    let cells = fs::read_to_string(input.join("cells.yaml")).unwrap();
    fs::write(
        model.join("cells.yaml"),
        cells
            .replace("growth_um3_per_min: 16", "growth_um3_per_min: 0")
            .replace("    divide_at_um: 10\n", ""),
    )
    .unwrap();
    let experiment = fs::read_to_string(input.join("experiment.yaml")).unwrap();
    fs::write(
        model.join("experiment.yaml"),
        experiment
            .replace("steps: 120", "steps: 100000000")
            .replace("snapshot_interval: 2", "snapshot_interval: 100000000"),
    )
    .unwrap();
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
    assert_eq!(record(&run).unwrap()["status"], "cancelled");
}
