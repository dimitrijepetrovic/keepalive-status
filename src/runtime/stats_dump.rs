//! Parser for the text dump keepalived writes to /tmp/keepalived.stats (or
//! `stats_dump_file`) in response to the STATS signal (SIGUSR2 by default).
//!
//! Format confirmed against a real `keepalived 2.2.8` capture (see
//! tests/fixtures/keepalived.stats.sample):
//!
//! ```text
//! VRRP Instance: VI_1
//!   Advertisements:
//!     Received: 0
//!     Sent: 10
//!   Became master: 1
//!   Released master: 0
//!   Packet Errors:
//!     ...
//! ```
//!
//! Unlike the DATA dump, fields are separated by `:` rather than `=`, and a
//! line with nothing after the colon (e.g. "Advertisements:") opens a
//! sub-section whose scope is exited once a line at or above its own
//! indentation is seen.

use std::collections::HashMap;

use super::InstanceStats;

pub fn parse(text: &str) -> HashMap<String, InstanceStats> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .map(|l| (indent_of(l), l.trim()))
        .filter(|(_, t)| !t.is_empty())
        .collect();

    let mut result = HashMap::new();
    let mut i = 0;
    while i < lines.len() {
        let (indent, text) = lines[i];
        if let Some(name) = text.strip_prefix("VRRP Instance:") {
            let base_indent = indent;
            let name = name.trim().to_string();
            let mut stats = InstanceStats::default();
            let mut section: Option<(String, usize)> = None;
            i += 1;
            while i < lines.len() && lines[i].0 > base_indent {
                let (li, lt) = lines[i];
                if let Some((_, sec_indent)) = &section {
                    if li <= *sec_indent {
                        section = None;
                    }
                }
                if let Some((k, v)) = lt.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    if val.is_empty() {
                        section = Some((key.to_string(), li));
                    } else {
                        apply(&mut stats, section.as_ref().map(|(s, _)| s.as_str()), key, val);
                    }
                }
                i += 1;
            }
            result.insert(name, stats);
        } else {
            i += 1;
        }
    }
    result
}

fn apply(stats: &mut InstanceStats, section: Option<&str>, key: &str, value: &str) {
    let Ok(n) = value.parse::<u64>() else { return };
    match (section, key) {
        (Some("Advertisements"), "Received") => stats.advert_rcvd = Some(n),
        (Some("Advertisements"), "Sent") => stats.advert_sent = Some(n),
        (None, "Became master") => stats.become_master = Some(n),
        (None, "Released master") => stats.release_master = Some(n),
        _ => {}
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/keepalived.stats.sample");

    #[test]
    fn parses_real_capture() {
        let stats = parse(FIXTURE);
        let vi = stats.get("VI_1").expect("VI_1 present");
        assert_eq!(vi.advert_rcvd, Some(0));
        assert_eq!(vi.advert_sent, Some(10));
        assert_eq!(vi.become_master, Some(1));
        assert_eq!(vi.release_master, Some(0));
    }
}
