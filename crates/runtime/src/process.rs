//! Process-group supervision keeps cancellation scoped to this run and its children.

use crate::Run;
use anyhow::{Context, Result, ensure};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

pub(crate) fn execute(
    run: &Run,
    mut command: Command,
    interrupt: &AtomicBool,
    capture: bool,
) -> Result<String> {
    ensure!(!run.cancelled(interrupt), "run cancelled");
    let mut log = OpenOptions::new()
        .append(true)
        .open(run.root.join("run.log"))?;
    writeln!(log, "\n$ {command:?}")?;
    let mut output = if capture {
        Some(tempfile::tempfile()?)
    } else {
        None
    };
    let stdout = output.as_ref().unwrap_or(&log).try_clone()?;
    let mut child = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(log.try_clone()?)
        .spawn()
        .with_context(|| format!("starting {}", command.get_program().to_string_lossy()))?;
    let group = -(child.id() as libc::pid_t);
    let mut stopping = None;
    let status = loop {
        if run.cancelled(interrupt) {
            if let Some(started) = stopping {
                if Instant::now() - started > Duration::from_secs(3) {
                    // Keep the leader unreaped until we have signalled its whole group.
                    unsafe { libc::kill(group, libc::SIGKILL) };
                    break child.wait()?;
                }
            } else {
                unsafe { libc::kill(group, libc::SIGTERM) };
                stopping = Some(Instant::now());
            }
        } else if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let mut text = String::new();
    if let Some(output) = &mut output {
        use std::io::{Seek, SeekFrom};
        output.seek(SeekFrom::Start(0))?;
        output.read_to_string(&mut text)?;
        log.write_all(text.as_bytes())?;
    }
    ensure!(!run.cancelled(interrupt), "run cancelled");
    ensure!(
        status.success(),
        "{} exited with {status}; see run.log",
        command.get_program().to_string_lossy()
    );
    Ok(text)
}
