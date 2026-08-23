//! Best-effort reverse DNS for VIP/peer addresses shown in the detail view.
//!
//! `dns_lookup::lookup_addr` (a thin wrapper over `getnameinfo`) has no
//! built-in timeout, and an unreachable resolver can otherwise stall the
//! whole command for several seconds per address. Each lookup runs on its
//! own thread with a short deadline; a slow/unresolvable address is reported
//! as unresolved rather than blocking. Results are cached for the process
//! lifetime so re-rendering (e.g. across sync-group and instance sections)
//! doesn't repeat the same lookup.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::mpsc;
use std::time::Duration;

use crate::runtime::address_of;

const LOOKUP_TIMEOUT: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct HostnameCache {
    cache: HashMap<IpAddr, Option<String>>,
}

impl HostnameCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve a VIP/peer entry (with or without a CIDR suffix) to a
    /// hostname, or `None` if it doesn't parse as an IP or has no PTR
    /// record / times out.
    pub fn resolve(&mut self, entry: &str) -> Option<String> {
        let ip: IpAddr = address_of(entry).parse().ok()?;
        if let Some(cached) = self.cache.get(&ip) {
            return cached.clone();
        }
        let result = lookup_with_timeout(ip);
        self.cache.insert(ip, result.clone());
        result
    }
}

fn lookup_with_timeout(ip: IpAddr) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(dns_lookup::lookup_addr(&ip).ok());
    });
    rx.recv_timeout(LOOKUP_TIMEOUT).ok().flatten()
}
