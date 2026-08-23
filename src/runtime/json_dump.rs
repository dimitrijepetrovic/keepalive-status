//! Parser for the JSON dump keepalived writes to /tmp/keepalived.json (or
//! `json_dump_file`) in response to the JSON signal — only available when
//! keepalived was built `--enable-json` (Ubuntu's package is; not every
//! distro's is, so this is a runtime capability check, not an assumption).
//!
//! Schema confirmed against a real `keepalived 2.2.8` capture (see
//! tests/fixtures/keepalived.json.sample): a top-level array of
//! `{ "data": {...}, "stats": {...} }` objects, one per vrrp_instance.
//! `state`/`wantstate` are numeric codes (1=BACKUP, 2=MASTER, 3=FAULT),
//! matching the DBus interface's convention.

use anyhow::{Context, Result};
use serde::Deserialize;
use time::OffsetDateTime;

use super::{InstanceStats, LiveInstance, VrrpState};

#[derive(Debug, Deserialize)]
struct JsonEntry {
    data: JsonData,
    #[serde(default)]
    stats: JsonStats,
}

#[derive(Debug, Deserialize)]
struct JsonData {
    iname: String,
    #[serde(default)]
    ifp_ifname: String,
    #[serde(default)]
    vrid: u16,
    #[serde(default)]
    base_priority: u16,
    #[serde(default)]
    effective_priority: u16,
    #[serde(default)]
    adver_int: f64,
    #[serde(default)]
    state: i64,
    #[serde(default)]
    wantstate: i64,
    #[serde(default)]
    vips: Vec<String>,
    #[serde(default)]
    last_transition: f64,
}

#[derive(Debug, Default, Deserialize)]
struct JsonStats {
    advert_rcvd: Option<u64>,
    advert_sent: Option<u64>,
    become_master: Option<u64>,
    release_master: Option<u64>,
}

pub fn parse(text: &str) -> Result<Vec<LiveInstance>> {
    let entries: Vec<JsonEntry> =
        serde_json::from_str(text).context("parsing keepalived JSON dump")?;
    Ok(entries.into_iter().map(to_live_instance).collect())
}

fn to_live_instance(entry: JsonEntry) -> LiveInstance {
    let d = entry.data;
    LiveInstance {
        name: d.iname,
        state: VrrpState::from_json_code(d.state),
        wantstate: Some(VrrpState::from_json_code(d.wantstate)),
        interface: if d.ifp_ifname.is_empty() { None } else { Some(d.ifp_ifname) },
        virtual_router_id: Some(d.vrid),
        priority: Some(d.base_priority),
        effective_priority: Some(d.effective_priority),
        advert_interval: Some(format_advert_interval(d.adver_int)),
        virtual_ips: d.vips,
        last_transition: humanize_timestamp(d.last_transition),
        // Not present in the JSON dump at all (confirmed against a real
        // BACKUP-state capture) — filled in separately from the DATA dump
        // via runtime::apply_data_supplement when JSON is the primary source.
        master_router: None,
        master_priority: None,
        stats: InstanceStats {
            advert_rcvd: entry.stats.advert_rcvd,
            advert_sent: entry.stats.advert_sent,
            become_master: entry.stats.become_master,
            release_master: entry.stats.release_master,
        },
    }
}

fn format_advert_interval(secs: f64) -> String {
    if secs.fract() == 0.0 {
        format!("{} sec", secs as i64)
    } else {
        format!("{secs:.3} sec")
    }
}

fn humanize_timestamp(epoch_secs: f64) -> Option<String> {
    if epoch_secs <= 0.0 {
        return None;
    }
    OffsetDateTime::from_unix_timestamp(epoch_secs as i64)
        .ok()
        .map(|t| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
                t.year(),
                u8::from(t.month()),
                t.day(),
                t.hour(),
                t.minute(),
                t.second()
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/keepalived.json.sample");

    #[test]
    fn parses_real_capture() {
        let instances = parse(FIXTURE).unwrap();
        assert_eq!(instances.len(), 1);
        let vi = &instances[0];
        assert_eq!(vi.name, "VI_1");
        assert_eq!(vi.state, VrrpState::Master);
        assert_eq!(vi.interface.as_deref(), Some("eth0"));
        assert_eq!(vi.virtual_router_id, Some(51));
        assert_eq!(vi.priority, Some(150));
        assert_eq!(vi.effective_priority, Some(150));
        assert_eq!(vi.advert_interval.as_deref(), Some("1 sec"));
        assert_eq!(vi.virtual_ips.len(), 2);
        assert_eq!(vi.stats.become_master, Some(1));
        assert_eq!(vi.stats.advert_sent, Some(10));
    }

    const BACKUP_FIXTURE: &str = include_str!("../../tests/fixtures/keepalived.json.backup-with-master.sample");

    #[test]
    fn json_dump_has_no_master_address_even_when_backup() {
        // Documents a real gap in keepalived's JSON dump: it carries
        // master_priority but never the master's address, unlike the text
        // DATA dump's "Master router = <ip>" line. This is why
        // apply_data_supplement exists.
        let instances = parse(BACKUP_FIXTURE).unwrap();
        assert_eq!(instances[0].state, VrrpState::Backup);
        assert_eq!(instances[0].master_router, None);
    }
}
