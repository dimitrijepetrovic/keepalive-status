use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::config::{self, ConfigModel};
use crate::model::{self, MergedModel};
use crate::runtime::{apply_data_supplement, apply_stats, data_dump, json_dump, process, signal, stats_dump, DumpSource, LiveInstance};

const DEFAULT_DATA_DUMP: &str = "/tmp/keepalived.data";
const DEFAULT_STATS_DUMP: &str = "/tmp/keepalived.stats";
const DEFAULT_JSON_DUMP: &str = "/tmp/keepalived.json";

pub struct GatherOptions<'a> {
    pub conf_path: &'a Path,
    pub pid_file: Option<&'a Path>,
    pub skip_signal: bool,
    pub config_only: bool,
}

/// Parse config, locate the running keepalived (unless `config_only`),
/// signal it for fresh state, parse whichever dump format it supports, and
/// merge the two into one model. Never hard-fails on missing keepalived /
/// permission errors — those become warnings and the config-only view.
pub fn gather(opts: GatherOptions) -> MergedModel {
    let mut warnings = Vec::new();

    let config: ConfigModel = match config::parse_config_file(opts.conf_path) {
        Ok(c) => c,
        Err(e) => {
            warnings.push(format!("could not parse {}: {e:#}", opts.conf_path.display()));
            ConfigModel::default()
        }
    };

    if opts.config_only {
        return model::merge(config, Vec::new(), DumpSource::None, warnings);
    }

    let Some(proc_info) = process::find_process(opts.pid_file) else {
        warnings.push(
            "keepalived does not appear to be running (no pid file or process found) — showing configured state only"
                .to_string(),
        );
        return model::merge(config, Vec::new(), DumpSource::None, warnings);
    };

    let binary = process::find_binary();
    let json_signal = binary
        .as_deref()
        .filter(|b| process::supports_json(b))
        .and_then(signal::discover_json_signal);

    let live_and_source = if opts.skip_signal {
        read_existing_dump(json_signal.is_some(), &mut warnings)
    } else {
        collect_live_state(proc_info.pid, json_signal, &mut warnings)
    };

    let (live, source) = live_and_source.unwrap_or((Vec::new(), DumpSource::None));
    model::merge(config, live, source, warnings)
}

fn collect_live_state(
    pid: i32,
    json_signal: Option<i32>,
    warnings: &mut Vec<String>,
) -> Option<(Vec<crate::runtime::LiveInstance>, DumpSource)> {
    if let Some(signum) = json_signal {
        let path = PathBuf::from(DEFAULT_JSON_DUMP);
        let before = SystemTime::now();
        match signal::send_json_signal(pid, signum)
            .and_then(|_| signal::wait_for_fresh_dump(&path, before))
        {
            Ok(()) => match std::fs::read_to_string(&path) {
                Ok(text) => match json_dump::parse(&text) {
                    Ok(mut instances) => {
                        // STATS still comes from the text stats dump; the
                        // JSON dump's own "stats" object is populated the
                        // same signal cycle, but sending STATS too keeps
                        // counters fresh even when a caller only watches.
                        if let Some(stats) = fetch_stats(pid, warnings) {
                            apply_stats(&mut instances, &stats);
                        }
                        // The JSON dump never carries the perceived
                        // master's address (confirmed against a real
                        // capture — only master_priority is there), so
                        // pull that one field from the text DATA dump too.
                        if let Some(supplement) = fetch_data_dump(pid, warnings) {
                            apply_data_supplement(&mut instances, &supplement);
                        }
                        return Some((instances, DumpSource::Json));
                    }
                    Err(e) => warnings.push(format!("could not parse {DEFAULT_JSON_DUMP}: {e:#}")),
                },
                Err(e) => warnings.push(format!("could not read {DEFAULT_JSON_DUMP}: {e}")),
            },
            Err(e) => warnings.push(format!("{e:#}")),
        }
    }

    // Fall back to (or primarily use) the text DATA + STATS dumps.
    let mut instances = fetch_data_dump(pid, warnings)?;
    if let Some(stats) = fetch_stats(pid, warnings) {
        apply_stats(&mut instances, &stats);
    }
    Some((instances, DumpSource::Text))
}

fn fetch_data_dump(pid: i32, warnings: &mut Vec<String>) -> Option<Vec<LiveInstance>> {
    let path = PathBuf::from(DEFAULT_DATA_DUMP);
    let before = SystemTime::now();
    match signal::send_data_signal(pid).and_then(|_| signal::wait_for_fresh_dump(&path, before)) {
        Ok(()) => match std::fs::read_to_string(&path) {
            Ok(text) => Some(data_dump::parse(&text)),
            Err(e) => {
                warnings.push(format!("could not read {DEFAULT_DATA_DUMP}: {e}"));
                None
            }
        },
        Err(e) => {
            warnings.push(format!("{e:#}"));
            None
        }
    }
}

fn fetch_stats(
    pid: i32,
    warnings: &mut Vec<String>,
) -> Option<std::collections::HashMap<String, crate::runtime::InstanceStats>> {
    let path = PathBuf::from(DEFAULT_STATS_DUMP);
    let before = SystemTime::now();
    match signal::send_stats_signal(pid).and_then(|_| signal::wait_for_fresh_dump(&path, before)) {
        Ok(()) => match std::fs::read_to_string(&path) {
            Ok(text) => Some(stats_dump::parse(&text)),
            Err(e) => {
                warnings.push(format!("could not read {DEFAULT_STATS_DUMP}: {e}"));
                None
            }
        },
        Err(e) => {
            warnings.push(format!("{e:#}"));
            None
        }
    }
}

/// `--no-signal` path: parse whatever dump files already exist without
/// asking keepalived to refresh them (useful when unprivileged, or when
/// avoiding the signal round-trip in a tight polling loop).
fn read_existing_dump(
    prefer_json: bool,
    warnings: &mut Vec<String>,
) -> Option<(Vec<crate::runtime::LiveInstance>, DumpSource)> {
    if prefer_json {
        if let Ok(text) = std::fs::read_to_string(DEFAULT_JSON_DUMP) {
            match json_dump::parse(&text) {
                Ok(mut instances) => {
                    if let Ok(stats_text) = std::fs::read_to_string(DEFAULT_STATS_DUMP) {
                        apply_stats(&mut instances, &stats_dump::parse(&stats_text));
                    }
                    if let Ok(data_text) = std::fs::read_to_string(DEFAULT_DATA_DUMP) {
                        apply_data_supplement(&mut instances, &data_dump::parse(&data_text));
                    }
                    return Some((instances, DumpSource::Json));
                }
                Err(e) => warnings.push(format!("could not parse {DEFAULT_JSON_DUMP}: {e:#}")),
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(DEFAULT_DATA_DUMP) {
        let mut instances = data_dump::parse(&text);
        if let Ok(stats_text) = std::fs::read_to_string(DEFAULT_STATS_DUMP) {
            apply_stats(&mut instances, &stats_dump::parse(&stats_text));
        }
        return Some((instances, DumpSource::Text));
    }
    warnings.push("no existing dump file found (pass without --no-signal to have keepalived refresh one)".into());
    None
}
