use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Result};

/// Fixed traditional signal numbers keepalived documents as its defaults.
const SIGUSR1: i32 = 10; // DATA dump
const SIGUSR2: i32 = 12; // STATS dump

const DUMP_WAIT_TIMEOUT: Duration = Duration::from_millis(1500);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

pub fn send_data_signal(pid: i32) -> Result<()> {
    send_raw(pid, SIGUSR1)
}

pub fn send_stats_signal(pid: i32) -> Result<()> {
    send_raw(pid, SIGUSR2)
}

/// The JSON dump signal is a realtime signal whose number isn't fixed
/// across builds, so it's discovered via `keepalived --signum=JSON`.
pub fn discover_json_signal(binary: &Path) -> Option<i32> {
    let output = Command::new(binary).arg("--signum=JSON").output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

pub fn send_json_signal(pid: i32, signum: i32) -> Result<()> {
    send_raw(pid, signum)
}

fn send_raw(pid: i32, signum: i32) -> Result<()> {
    let ret = unsafe { libc::kill(pid, signum) };
    if ret != 0 {
        let errno = std::io::Error::last_os_error();
        if errno.raw_os_error() == Some(libc::EPERM) {
            bail!(
                "permission denied signaling keepalived (pid {pid}); run as root or the user keepalived runs as"
            );
        }
        bail!("failed to signal keepalived (pid {pid}): {errno}");
    }
    Ok(())
}

/// Poll `path`'s mtime until it advances past `after`, or bail after a
/// bounded timeout. keepalived writes its dump files asynchronously in
/// response to the signal, so a fixed sleep would either race or waste time.
pub fn wait_for_fresh_dump(path: &Path, after: SystemTime) -> Result<()> {
    let start = Instant::now();
    loop {
        if let Ok(meta) = std::fs::metadata(path) {
            if let Ok(modified) = meta.modified() {
                if modified >= after {
                    return Ok(());
                }
            }
        }
        if start.elapsed() > DUMP_WAIT_TIMEOUT {
            bail!(
                "timed out waiting for keepalived to update {} (is it running and able to write there?)",
                path.display()
            );
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}
