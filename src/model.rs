use std::collections::HashMap;

use serde::Serialize;

use crate::config::{ConfigModel, ConfiguredInstance};
use crate::runtime::{address_of, DumpSource, LiveInstance};

#[derive(Debug, Clone, Serialize)]
pub struct Instance {
    pub name: String,
    pub configured: Option<ConfiguredInstance>,
    pub live: Option<LiveInstance>,
}

impl Instance {
    /// All addresses that identify "the other members of this VRRP
    /// instance's group": configured unicast peers, plus (for a live
    /// BACKUP/FAULT instance) the master's address as learned from received
    /// VRRP advertisements — the only source for that when running plain
    /// multicast VRRP, where there's no static peer list to read from config.
    pub fn group_peers(&self) -> Vec<String> {
        let mut peers: Vec<String> =
            self.configured.as_ref().map(|c| c.unicast_peers.clone()).unwrap_or_default();
        if let Some(master) = self.live.as_ref().and_then(|l| l.master_router.as_ref()) {
            if !peers.iter().any(|p| address_of(p) == master.as_str()) {
                peers.push(master.clone());
            }
        }
        peers
    }
}

#[derive(Debug, Serialize)]
pub struct MergedModel {
    pub instances: Vec<Instance>,
    pub sync_groups: Vec<crate::config::ConfiguredSyncGroup>,
    pub source: DumpSource,
    pub warnings: Vec<String>,
}

pub fn merge(config: ConfigModel, live: Vec<LiveInstance>, source: DumpSource, mut warnings: Vec<String>) -> MergedModel {
    warnings.dedup();
    let mut by_name: HashMap<String, LiveInstance> =
        live.into_iter().map(|l| (l.name.clone(), l)).collect();

    let mut instances: Vec<Instance> = config
        .instances
        .into_iter()
        .map(|c| {
            let live = by_name.remove(&c.name);
            Instance { name: c.name.clone(), configured: Some(c), live }
        })
        .collect();

    // Live instances with no matching config entry (e.g. config unreadable,
    // or the instance was added after the last reload) still get shown.
    let mut leftover: Vec<Instance> = by_name
        .into_iter()
        .map(|(name, l)| Instance { name, configured: None, live: Some(l) })
        .collect();
    instances.append(&mut leftover);

    MergedModel { instances, sync_groups: config.sync_groups, source, warnings }
}
