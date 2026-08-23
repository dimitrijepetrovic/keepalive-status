pub mod data_dump;
pub mod json_dump;
pub mod process;
pub mod signal;
pub mod stats_dump;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum VrrpState {
    Master,
    Backup,
    Fault,
    Unknown,
}

impl VrrpState {
    /// Parse the text dump's `State = MASTER` style value.
    pub fn from_text(s: &str) -> Self {
        match s.trim().to_ascii_uppercase().as_str() {
            "MASTER" => VrrpState::Master,
            "BACKUP" => VrrpState::Backup,
            "FAULT" => VrrpState::Fault,
            _ => VrrpState::Unknown,
        }
    }

    /// Map the JSON/DBus numeric state code (1=BACKUP, 2=MASTER, 3=FAULT).
    pub fn from_json_code(n: i64) -> Self {
        match n {
            1 => VrrpState::Backup,
            2 => VrrpState::Master,
            3 => VrrpState::Fault,
            _ => VrrpState::Unknown,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            VrrpState::Master => "MASTER",
            VrrpState::Backup => "BACKUP",
            VrrpState::Fault => "FAULT",
            VrrpState::Unknown => "UNKNOWN",
        }
    }
}

impl std::fmt::Display for VrrpState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct InstanceStats {
    pub advert_rcvd: Option<u64>,
    pub advert_sent: Option<u64>,
    pub become_master: Option<u64>,
    pub release_master: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveInstance {
    pub name: String,
    pub state: VrrpState,
    pub wantstate: Option<VrrpState>,
    pub interface: Option<String>,
    pub virtual_router_id: Option<u16>,
    pub priority: Option<u16>,
    pub effective_priority: Option<u16>,
    pub advert_interval: Option<String>,
    pub virtual_ips: Vec<String>,
    pub last_transition: Option<String>,
    /// The peer currently perceived as master, learned live via received
    /// VRRP advertisements — only known (and only meaningful) while this
    /// instance is BACKUP/FAULT. Only present in the text DATA dump; the
    /// JSON dump omits the master's address entirely (confirmed against a
    /// real capture), so this is filled in even when JSON is the primary
    /// data source by also parsing the DATA dump for this one field.
    pub master_router: Option<String>,
    pub master_priority: Option<u16>,
    pub stats: InstanceStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum DumpSource {
    /// keepalived isn't running / couldn't be reached — configured state only.
    None,
    Json,
    Text,
}

impl std::fmt::Display for DumpSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            DumpSource::None => "none (config only)",
            DumpSource::Json => "json dump",
            DumpSource::Text => "text dump",
        };
        write!(f, "{s}")
    }
}

/// Pull the bare address out of a VIP/peer entry, which may carry extra
/// tokens ("192.168.1.100/24 dev eth0 scope global") or a CIDR suffix
/// ("192.168.1.100/24") — either way, the address is the first token up to
/// the first '/'.
pub fn address_of(entry: &str) -> &str {
    let first = entry.split_whitespace().next().unwrap_or(entry);
    first.split('/').next().unwrap_or(first)
}

/// Merge a STATS dump's per-instance counters into DATA/JSON-derived
/// instances, matched by name.
pub fn apply_stats(instances: &mut [LiveInstance], stats: &std::collections::HashMap<String, InstanceStats>) {
    for inst in instances.iter_mut() {
        if let Some(s) = stats.get(&inst.name) {
            inst.stats = s.clone();
        }
    }
}

/// Fill in fields the JSON dump doesn't carry (currently: the perceived
/// master's address/priority) from a DATA-dump-derived instance list,
/// matched by name. Leaves everything else untouched.
pub fn apply_data_supplement(instances: &mut [LiveInstance], supplement: &[LiveInstance]) {
    let by_name: std::collections::HashMap<&str, &LiveInstance> =
        supplement.iter().map(|s| (s.name.as_str(), s)).collect();
    for inst in instances.iter_mut() {
        if let Some(s) = by_name.get(inst.name.as_str()) {
            inst.master_router = s.master_router.clone();
            inst.master_priority = s.master_priority;
        }
    }
}
