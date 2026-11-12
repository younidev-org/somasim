//! Exercises the CLI, persistent run state, and OS cancellation with a small child process.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_somasim"))
}

fn model() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/tumor-spheroid")
}

fn fake_engine(path: &Path, source: &str) {
    let binary = path.join("biodynamo");
    fs::write(&binary, source).unwrap();
    fs::set_permissions(binary, fs::Permissions::from_mode(0o755)).unwrap();
}

fn status(run: &Path) -> String {
    let record = fs::read_to_string(run.join("run.json")).unwrap();
    serde_json::from_str::<serde_json::Value>(&record).unwrap()["status"]
        .as_str()
        .unwrap()
        .into()
}

#[test]
fn failed_engine_leaves_inspectable_logs() {
    let temporary = tempfile::tempdir().unwrap();
    let run = temporary.path().join("run");
    fake_engine(
        temporary.path(),
        "#!/bin/sh\necho engine-failure >&2\nexit 7\n",
    );
    let exit = cli()
        .arg("build")
        .arg(model())
        .arg(&run)
        .arg("--native")
        .env("PATH", temporary.path())
        .output()
        .unwrap();
    assert!(!exit.status.success());
    assert_eq!(status(&run), "failed");
    let inspection = cli()
        .args(["inspect", "--logs"])
        .arg(&run)
        .output()
        .unwrap();
    assert!(inspection.status.success());
    assert!(String::from_utf8_lossy(&inspection.stderr).contains("engine-failure"));
}

#[test]
fn stop_cancels_an_active_build() {
    let temporary = tempfile::tempdir().unwrap();
    let run = temporary.path().join("run");
    fake_engine(
        temporary.path(),
        r#"#!/bin/sh
/bin/sh -c 'trap "" TERM; echo "$$" > child.pid; exec /bin/sleep 20' &
wait
"#,
    );
    let mut process = cli()
        .arg("build")
        .arg(model())
        .arg(&run)
        .arg("--native")
        .env("PATH", temporary.path())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let pid_file = run.join("project/child.pid");
    while !pid_file.exists() && start.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(20));
    }
    let pid = fs::read_to_string(pid_file).unwrap();
    let pid = pid.trim();
    let stopped = cli().arg("stop").arg(&run).output().unwrap();
    assert!(stopped.status.success());
    assert!(!process.wait().unwrap().success());
    assert!(start.elapsed() < Duration::from_secs(6));
    assert_eq!(status(&run), "cancelled");
    let state = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let child_alive = state
        .rsplit_once(") ")
        .is_some_and(|(_, tail)| !tail.starts_with('Z'));
    if child_alive {
        let _ = Command::new("/bin/kill").args(["-KILL", pid]).status();
    }
    assert!(!child_alive, "cancelled run left an active descendant");
}
