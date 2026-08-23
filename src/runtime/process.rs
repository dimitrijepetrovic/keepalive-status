use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Default locations checked for keepalived's pid file, in order.
pub const DEFAULT_PID_FILES: &[&str] = &["/run/keepalived.pid", "/var/run/keepalived.pid"];

/// Default locations checked for the keepalived binary itself, used only to
/// probe `-v` for compile-time JSON support.
const DEFAULT_BINARIES: &[&str] = &["/usr/sbin/keepalived", "/sbin/keepalived", "keepalived"];

pub struct ProcessInfo {
    pub pid: i32,
}

/// Find the running keepalived parent process. Tries pid-file candidates
/// first (authoritative: that's the parent, not a vrrp/checker child), then
/// falls back to scanning /proc for a process named "keepalived".
pub fn find_process(pid_file_override: Option<&Path>) -> Option<ProcessInfo> {
    let candidates: Vec<PathBuf> = match pid_file_override {
        Some(p) => vec![p.to_path_buf()],
        None => DEFAULT_PID_FILES.iter().map(PathBuf::from).collect(),
    };

    for candidate in &candidates {
        if let Ok(contents) = fs::read_to_string(candidate) {
            if let Ok(pid) = contents.trim().parse::<i32>() {
                if is_alive(pid) {
                    return Some(ProcessInfo { pid });
                }
            }
        }
    }

    // Fallback: scan /proc for a process whose comm is "keepalived" and
    // whose parent is not itself another keepalived process (the parent
    // process is the one that owns vrrp/checker children, so it's the
    // one NOT reporting a keepalived parent).
    scan_proc_for_parent()
}

fn scan_proc_for_parent() -> Option<ProcessInfo> {
    let entries = fs::read_dir("/proc").ok()?;
    let mut keepalived_pids = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let pid: i32 = match file_name.to_str().and_then(|s| s.parse().ok()) {
            Some(p) => p,
            None => continue,
        };
        let comm_path = entry.path().join("comm");
        if let Ok(comm) = fs::read_to_string(&comm_path) {
            if comm.trim() == "keepalived" {
                let ppid = read_ppid(pid).unwrap_or(0);
                keepalived_pids.push((pid, ppid));
            }
        }
    }
    // The parent is the keepalived process whose ppid is NOT itself in the
    // set of keepalived pids we found.
    let pid_set: std::collections::HashSet<i32> =
        keepalived_pids.iter().map(|(pid, _)| *pid).collect();
    keepalived_pids
        .into_iter()
        .find(|(_, ppid)| !pid_set.contains(ppid))
        .map(|(pid, _)| ProcessInfo { pid })
}

fn read_ppid(pid: i32) -> Option<i32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Format: "pid (comm) state ppid ..." — comm may contain spaces/parens,
    // so parse from the last ')' rather than naive whitespace splitting.
    let after_comm = stat.rsplit_once(')')?.1;
    let fields: Vec<&str> = after_comm.split_whitespace().collect();
    // fields[0] = state, fields[1] = ppid
    fields.get(1)?.parse().ok()
}

/// `kill(pid, 0)` existence check.
pub fn is_alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Locate the keepalived binary for `-v` probing.
pub fn find_binary() -> Option<PathBuf> {
    for candidate in DEFAULT_BINARIES {
        let path = Path::new(candidate);
        if path.is_absolute() {
            if path.exists() {
                return Some(path.to_path_buf());
            }
        } else if which(candidate).is_some() {
            return Some(PathBuf::from(candidate));
        }
    }
    None
}

fn which(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(bin))
        .find(|p| p.exists())
}

/// Probe `keepalived -v` output for compile-time JSON support
/// (`--enable-json`, printed as a build option). Best-effort: if the
/// probe fails for any reason, assume JSON is unsupported and fall back
/// to the text dump format.
pub fn supports_json(binary: &Path) -> bool {
    let Ok(output) = Command::new(binary).arg("-v").output() else {
        return false;
    };
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    combined.to_ascii_uppercase().contains("JSON")
}
