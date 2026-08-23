//! Parser for the text dump keepalived writes to /tmp/keepalived.data (or
//! `state_dump_file`) in response to the DATA signal (SIGUSR1 by default).
//!
//! Format confirmed against a real `keepalived 2.2.8` capture (see
//! tests/fixtures/keepalived.data.sample), not just documentation:
//!
//! ```text
//! ------< VRRP Topology >------
//!  VRRP Instance = VI_1
//!    State = MASTER
//!    Interface = eth0
//!    Virtual Router ID = 51
//!    Priority = 150
//!    Effective priority = 150
//!    Advert interval = 1 sec
//!    Virtual IP (2):
//!      192.168.55.100/24 dev eth0 scope global set
//! ------< VRRP Sockpool >------
//!  ...
//! ```
//!
//! Instance fields are 2 spaces deeper than the "VRRP Instance = " line;
//! virtual IP entries are 2 spaces deeper again than the "Virtual IP (n):"
//! header. Parsing is indentation-driven rather than fixed-column, since
//! that's the only structural signal keepalived's dump actually commits to.

use std::collections::HashMap;

use super::{InstanceStats, LiveInstance, VrrpState};

pub fn parse(text: &str) -> Vec<LiveInstance> {
    let topology = extract_section(text, "VRRP Topology");
    let lines: Vec<(usize, &str)> = topology
        .lines()
        .map(|l| (indent_of(l), l.trim_end()))
        .map(|(i, l)| (i, l.trim_start()))
        .filter(|(_, t)| !t.is_empty())
        .collect();

    let mut instances = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let (indent, text) = lines[i];
        if let Some(name) = text.strip_prefix("VRRP Instance = ") {
            let inst_indent = indent;
            let mut fields: HashMap<String, String> = HashMap::new();
            let mut vips = Vec::new();
            i += 1;
            let mut vip_section_indent: Option<usize> = None;
            while i < lines.len() && lines[i].0 > inst_indent {
                let (li, lt) = lines[i];
                if let Some(hi) = vip_section_indent {
                    if li > hi {
                        vips.push(lt.to_string());
                        i += 1;
                        continue;
                    } else {
                        vip_section_indent = None;
                    }
                }
                if lt.starts_with("Virtual IP (") && lt.ends_with("):") {
                    vip_section_indent = Some(li);
                } else if let Some((k, v)) = lt.split_once(" = ") {
                    fields.insert(k.trim().to_string(), v.trim().to_string());
                }
                i += 1;
            }
            instances.push(build_instance(name.trim().to_string(), fields, vips));
        } else {
            i += 1;
        }
    }
    instances
}

fn build_instance(name: String, fields: HashMap<String, String>, vips: Vec<String>) -> LiveInstance {
    LiveInstance {
        name,
        state: fields.get("State").map(|s| VrrpState::from_text(s)).unwrap_or(VrrpState::Unknown),
        wantstate: fields.get("Wantstate").map(|s| VrrpState::from_text(s)),
        interface: fields.get("Interface").cloned(),
        virtual_router_id: fields.get("Virtual Router ID").and_then(|s| s.parse().ok()),
        priority: fields.get("Priority").and_then(|s| s.parse().ok()),
        effective_priority: fields.get("Effective priority").and_then(|s| s.parse().ok()),
        advert_interval: fields.get("Advert interval").cloned(),
        virtual_ips: vips,
        last_transition: fields.get("Last transition").map(|s| humanize_transition(s)),
        master_router: fields.get("Master router").cloned(),
        master_priority: fields.get("Master priority").and_then(|s| s.parse().ok()),
        stats: InstanceStats::default(),
    }
}

/// "Last transition" values look like "1787479411.939675 (Sun Aug 23
/// 10:03:31.939675 2026)" — keep the human-readable parenthesized part
/// when present, otherwise fall back to the raw value.
fn humanize_transition(raw: &str) -> String {
    if let Some(start) = raw.find('(') {
        if let Some(end) = raw.rfind(')') {
            if end > start {
                return raw[start + 1..end].to_string();
            }
        }
    }
    raw.to_string()
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn extract_section<'a>(text: &'a str, name: &str) -> &'a str {
    let marker = format!("------< {name} >------");
    let Some(idx) = text.find(&marker) else {
        return "";
    };
    let rest = &text[idx + marker.len()..];
    let end = rest.find("------<").unwrap_or(rest.len());
    &rest[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/keepalived.data.sample");

    #[test]
    fn parses_real_capture() {
        let instances = parse(FIXTURE);
        assert_eq!(instances.len(), 1);
        let vi = &instances[0];
        assert_eq!(vi.name, "VI_1");
        assert_eq!(vi.state, VrrpState::Master);
        assert_eq!(vi.wantstate, Some(VrrpState::Master));
        assert_eq!(vi.interface.as_deref(), Some("eth0"));
        assert_eq!(vi.virtual_router_id, Some(51));
        assert_eq!(vi.priority, Some(150));
        assert_eq!(vi.effective_priority, Some(150));
        assert_eq!(vi.advert_interval.as_deref(), Some("1 sec"));
        assert_eq!(vi.virtual_ips.len(), 2);
        assert_eq!(vi.virtual_ips[0], "192.168.55.100/24 dev eth0 scope global set");
        assert_eq!(vi.virtual_ips[1], "192.168.55.101/24 dev eth0 scope global label eth0:1 set");
        assert!(vi.last_transition.is_some());
        assert_eq!(vi.master_router, None);
    }

    const BACKUP_FIXTURE: &str = include_str!("../../tests/fixtures/keepalived.data.backup-with-master.sample");

    #[test]
    fn parses_master_router_when_backup() {
        let instances = parse(BACKUP_FIXTURE);
        assert_eq!(instances.len(), 1);
        let vi = &instances[0];
        assert_eq!(vi.state, VrrpState::Backup);
        assert_eq!(vi.master_router.as_deref(), Some("172.19.0.2"));
        assert_eq!(vi.master_priority, Some(150));
    }
}
