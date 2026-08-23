use comfy_table::{Cell, Color, ContentArrangement, Table};

use crate::model::{Instance, MergedModel};
use crate::runtime::{address_of, VrrpState};

pub fn render_brief(model: &MergedModel) -> String {
    let mut table = Table::new();
    table.load_preset(comfy_table::presets::UTF8_FULL);
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec!["INSTANCE", "IFACE", "VRID", "STATE (cfg/live)", "PRIO (cfg/eff)", "VIPS", "PEERS"]);

    let mut instances: Vec<&Instance> = model.instances.iter().collect();
    instances.sort_by(|a, b| a.name.cmp(&b.name));

    for inst in instances {
        let iface = inst
            .live
            .as_ref()
            .and_then(|l| l.interface.clone())
            .or_else(|| inst.configured.as_ref().and_then(|c| c.interface.clone()))
            .unwrap_or_else(|| "-".into());

        let vrid = inst
            .live
            .as_ref()
            .and_then(|l| l.virtual_router_id)
            .or_else(|| inst.configured.as_ref().and_then(|c| c.virtual_router_id))
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());

        let cfg_state = inst.configured.as_ref().and_then(|c| c.state.clone()).unwrap_or_else(|| "-".into());
        let live_state = inst.live.as_ref().map(|l| l.state);
        let live_state_str = live_state.map(|s| s.as_str().to_string()).unwrap_or_else(|| "-".into());

        let cfg_prio = inst.configured.as_ref().and_then(|c| c.priority).map(|p| p.to_string()).unwrap_or_else(|| "-".into());
        let eff_prio = inst.live.as_ref().and_then(|l| l.effective_priority).map(|p| p.to_string()).unwrap_or_else(|| "-".into());

        let vips: Vec<String> = inst
            .live
            .as_ref()
            .map(|l| l.virtual_ips.iter().map(|v| first_token(v)).collect())
            .filter(|v: &Vec<String>| !v.is_empty())
            .or_else(|| inst.configured.as_ref().map(|c| c.virtual_ips.iter().map(|v| first_token(v)).collect()))
            .unwrap_or_default();
        let vip_cell = if vips.is_empty() { "-".to_string() } else { vips.join(", ") };

        let peers: Vec<String> = inst.group_peers().iter().map(|p| address_of(p).to_string()).collect();
        let peer_cell = if peers.is_empty() { "-".to_string() } else { peers.join(", ") };

        let mut state_cell = Cell::new(format!("{cfg_state} / {live_state_str}"));
        state_cell = match live_state {
            Some(VrrpState::Master) => state_cell.fg(Color::Green),
            Some(VrrpState::Backup) => state_cell.fg(Color::Yellow),
            Some(VrrpState::Fault) => state_cell.fg(Color::Red),
            _ => state_cell,
        };

        table.add_row(vec![
            Cell::new(&inst.name),
            Cell::new(iface),
            Cell::new(vrid),
            state_cell,
            Cell::new(format!("{cfg_prio} / {eff_prio}")),
            Cell::new(vip_cell),
            Cell::new(peer_cell),
        ]);
    }

    let mut out = table.to_string();
    if model.source == crate::runtime::DumpSource::None {
        out.push_str("\n(configured state only — ");
        out.push_str(if model.warnings.is_empty() {
            "no live data source"
        } else {
            "see warnings below"
        });
        out.push(')');
    }
    for w in &model.warnings {
        out.push_str("\nwarning: ");
        out.push_str(w);
    }
    out
}

fn first_token(s: &str) -> String {
    s.split_whitespace().next().unwrap_or(s).to_string()
}
