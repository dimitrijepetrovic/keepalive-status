use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ConfiguredInstance {
    pub name: String,
    pub sync_group: Option<String>,
    pub state: Option<String>,
    pub interface: Option<String>,
    pub virtual_router_id: Option<u16>,
    pub priority: Option<u16>,
    pub advert_int: Option<String>,
    pub nopreempt: bool,
    pub virtual_ips: Vec<String>,
    pub auth_type: Option<String>,
    pub track_interfaces: Vec<String>,
    pub track_scripts: Vec<String>,
    /// The other keepalived nodes in this VRRP instance's redundancy group,
    /// configured via `unicast_peer { ... }`. Empty when running multicast.
    pub unicast_peers: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ConfiguredSyncGroup {
    pub name: String,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ConfigModel {
    pub instances: Vec<ConfiguredInstance>,
    pub sync_groups: Vec<ConfiguredSyncGroup>,
}

#[cfg(test)]
impl ConfigModel {
    pub fn instance(&self, name: &str) -> Option<&ConfiguredInstance> {
        self.instances.iter().find(|i| i.name == name)
    }
}
