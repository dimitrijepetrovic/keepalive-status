use std::fmt::Write as _;

use crate::model::{Instance, MergedModel};
use crate::resolve::HostnameCache;
use crate::runtime::address_of;

pub fn render_detail(model: &MergedModel, hosts: &mut HostnameCache) -> String {
    let mut out = String::new();
    let mut instances: Vec<&Instance> = model.instances.iter().collect();
    instances.sort_by(|a, b| a.name.cmp(&b.name));

    let _ = writeln!(out, "data source: {}", model.source);
    if !model.sync_groups.is_empty() {
        let _ = writeln!(out, "sync groups:");
        for g in &model.sync_groups {
            let _ = writeln!(out, "  {}:", g.name);
            for member in &g.members {
                let _ = writeln!(out, "    {}", describe_member(model, member, hosts));
            }
        }
    }
    out.push('\n');

    for inst in instances {
        let _ = writeln!(out, "== {} ==", inst.name);
        if let Some(c) = &inst.configured {
            let _ = writeln!(out, "  configured:");
            let _ = writeln!(out, "    state             = {}", c.state.as_deref().unwrap_or("-"));
            let _ = writeln!(out, "    interface         = {}", c.interface.as_deref().unwrap_or("-"));
            let _ = writeln!(
                out,
                "    virtual_router_id = {}",
                c.virtual_router_id.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
            );
            let _ = writeln!(out, "    priority          = {}", c.priority.map(|v| v.to_string()).unwrap_or_else(|| "-".into()));
            let _ = writeln!(out, "    advert_int        = {}", c.advert_int.as_deref().unwrap_or("-"));
            let _ = writeln!(out, "    nopreempt         = {}", c.nopreempt);
            let _ = writeln!(out, "    auth_type         = {}", c.auth_type.as_deref().unwrap_or("-"));
            if let Some(sg) = &c.sync_group {
                let _ = writeln!(out, "    sync_group        = {sg}");
            }
            if !c.virtual_ips.is_empty() {
                let _ = writeln!(out, "    virtual_ipaddress = [{}]", c.virtual_ips.join(", "));
            }
            if !c.unicast_peers.is_empty() {
                let peers: Vec<String> = c.unicast_peers.iter().map(|p| with_hostname(p, hosts)).collect();
                let _ = writeln!(out, "    unicast_peer      = [{}]", peers.join(", "));
            }
            if !c.track_interfaces.is_empty() {
                let _ = writeln!(out, "    track_interface   = [{}]", c.track_interfaces.join(", "));
            }
            if !c.track_scripts.is_empty() {
                let _ = writeln!(out, "    track_script      = [{}]", c.track_scripts.join(", "));
            }
        } else {
            let _ = writeln!(out, "  configured: (not found in keepalived.conf)");
        }

        if let Some(l) = &inst.live {
            let _ = writeln!(out, "  live:");
            let _ = writeln!(out, "    state             = {}", l.state);
            let _ = writeln!(out, "    wantstate         = {}", l.wantstate.map(|s| s.to_string()).unwrap_or_else(|| "-".into()));
            let _ = writeln!(out, "    interface         = {}", l.interface.as_deref().unwrap_or("-"));
            let _ = writeln!(
                out,
                "    effective_priority = {}",
                l.effective_priority.map(|v| v.to_string()).unwrap_or_else(|| "-".into())
            );
            let _ = writeln!(out, "    advert_interval   = {}", l.advert_interval.as_deref().unwrap_or("-"));
            let _ = writeln!(out, "    last_transition   = {}", l.last_transition.as_deref().unwrap_or("-"));
            if let Some(master) = &l.master_router {
                let prio = l.master_priority.map(|p| p.to_string()).unwrap_or_else(|| "-".into());
                let _ = writeln!(out, "    master_router     = {} (priority {prio})", with_hostname(master, hosts));
            }
            if !l.virtual_ips.is_empty() {
                let _ = writeln!(out, "    virtual_ips       = [{}]", l.virtual_ips.join(", "));
            }
            let _ = writeln!(out, "  stats:");
            let _ = writeln!(out, "    advert_rcvd       = {}", opt_u64(l.stats.advert_rcvd));
            let _ = writeln!(out, "    advert_sent       = {}", opt_u64(l.stats.advert_sent));
            let _ = writeln!(out, "    become_master     = {}", opt_u64(l.stats.become_master));
            let _ = writeln!(out, "    release_master    = {}", opt_u64(l.stats.release_master));
        } else {
            let _ = writeln!(out, "  live: (no data — keepalived not running or unreachable)");
        }
        out.push('\n');
    }

    for w in &model.warnings {
        let _ = writeln!(out, "warning: {w}");
    }

    out
}

fn opt_u64(v: Option<u64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "-".into())
}

/// "<address> (<hostname>)", or just "<address>" if it has no PTR record.
fn with_hostname(entry: &str, hosts: &mut HostnameCache) -> String {
    let addr = address_of(entry);
    match hosts.resolve(entry) {
        Some(name) => format!("{addr} ({name})"),
        None => addr.to_string(),
    }
}

/// One line describing a sync group member: its interface and VIPs
/// (resolved to hostnames where possible), for the given instance name.
fn describe_member(model: &MergedModel, name: &str, hosts: &mut HostnameCache) -> String {
    let Some(inst) = model.instances.iter().find(|i| i.name == name) else {
        return format!("{name} (not found in keepalived.conf)");
    };

    let iface = inst
        .live
        .as_ref()
        .and_then(|l| l.interface.clone())
        .or_else(|| inst.configured.as_ref().and_then(|c| c.interface.clone()))
        .unwrap_or_else(|| "-".into());

    let vips: Vec<String> = inst
        .live
        .as_ref()
        .map(|l| l.virtual_ips.clone())
        .filter(|v| !v.is_empty())
        .or_else(|| inst.configured.as_ref().map(|c| c.virtual_ips.clone()))
        .unwrap_or_default();
    let vip_strs: Vec<String> = vips.iter().map(|v| with_hostname(v, hosts)).collect();
    let vip_display = if vip_strs.is_empty() { "-".to_string() } else { vip_strs.join(", ") };

    let peer_strs: Vec<String> = inst.group_peers().iter().map(|p| with_hostname(p, hosts)).collect();
    let peer_display = if peer_strs.is_empty() { "-".to_string() } else { peer_strs.join(", ") };

    format!("{name} ({iface}): vips=[{vip_display}] peers=[{peer_display}]")
}
