use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::model::{ConfigModel, ConfiguredInstance, ConfiguredSyncGroup};

#[derive(Debug, Clone)]
enum Node {
    Block { header: Vec<String>, children: Vec<Node> },
    Line(Vec<String>),
}

/// Parse a keepalived.conf file (following `include` directives) into a ConfigModel.
pub fn parse_config_file(path: &Path) -> Result<ConfigModel> {
    let mut seen = HashSet::new();
    let text = load_with_includes(path, &mut seen)?;
    let lines = tokenize_lines(&text);
    let mut pos = 0usize;
    let nodes = parse_block(&lines, &mut pos);
    Ok(build_model(&nodes))
}

/// Read `path`, splicing in the contents of any `include <glob>` lines
/// (relative to the including file's directory), recursively, guarding
/// against include cycles.
fn load_with_includes(path: &Path, seen: &mut HashSet<PathBuf>) -> Result<String> {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !seen.insert(canon.clone()) {
        return Ok(String::new());
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("reading config file {}", path.display()))?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));

    let mut out = String::new();
    for line in raw.lines() {
        let stripped = strip_comment(line);
        let words: Vec<&str> = stripped.split_whitespace().collect();
        if words.first() == Some(&"include") && words.len() >= 2 {
            let pattern = words[1];
            let full_pattern = if Path::new(pattern).is_absolute() {
                pattern.to_string()
            } else {
                base_dir.join(pattern).to_string_lossy().into_owned()
            };
            let mut matched_any = false;
            if let Ok(paths) = glob::glob(&full_pattern) {
                for entry in paths.flatten() {
                    matched_any = true;
                    let included = load_with_includes(&entry, seen)
                        .with_context(|| format!("including {}", entry.display()))?;
                    out.push_str(&included);
                    out.push('\n');
                }
            }
            if !matched_any {
                // Not fatal: keepalived tolerates includes that match nothing.
                continue;
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    Ok(out)
}

fn strip_comment(line: &str) -> &str {
    match line.find(['#', '!']) {
        Some(i) => &line[..i],
        None => line,
    }
}

/// Split a raw line into tokens, treating `{`/`}` as standalone tokens
/// even when glued to an adjacent word (e.g. "VI_1{" -> ["VI_1", "{"]).
fn tokenize_lines(input: &str) -> Vec<Vec<String>> {
    input
        .lines()
        .map(strip_comment)
        .filter_map(|line| {
            let mut tokens = Vec::new();
            for word in line.split_whitespace() {
                split_braces(word, &mut tokens);
            }
            if tokens.is_empty() { None } else { Some(tokens) }
        })
        .collect()
}

fn split_braces(word: &str, out: &mut Vec<String>) {
    let mut cur = String::new();
    for ch in word.chars() {
        if ch == '{' || ch == '}' {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            out.push(ch.to_string());
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
}

/// Parse lines-of-tokens into a tree of blocks/statements. A line ending in
/// "{" opens a block (closed by a following line that is just "}"); any
/// other line is a standalone statement. keepalived.conf has no statement
/// terminator other than the newline, so line boundaries carry meaning.
fn parse_block(lines: &[Vec<String>], pos: &mut usize) -> Vec<Node> {
    let mut nodes = Vec::new();
    while *pos < lines.len() {
        let line = &lines[*pos];
        if line.len() == 1 && line[0] == "}" {
            *pos += 1;
            return nodes;
        }
        if line.last().map(String::as_str) == Some("{") {
            let header = line[..line.len() - 1].to_vec();
            *pos += 1;
            let children = parse_block(lines, pos);
            nodes.push(Node::Block { header, children });
        } else {
            nodes.push(Node::Line(line.clone()));
            *pos += 1;
        }
    }
    nodes
}

fn build_model(nodes: &[Node]) -> ConfigModel {
    let mut model = ConfigModel::default();
    for node in nodes {
        if let Node::Block { header, children } = node {
            match header.first().map(String::as_str) {
                Some("vrrp_instance") => {
                    let name = header.get(1).cloned().unwrap_or_default();
                    model.instances.push(build_instance(name, children));
                }
                Some("vrrp_sync_group") => {
                    let name = header.get(1).cloned().unwrap_or_default();
                    model.sync_groups.push(build_sync_group(name, children));
                }
                _ => {}
            }
        }
    }
    // Back-fill each instance's sync_group from the groups that name it.
    for group in &model.sync_groups {
        for member in &group.members {
            if let Some(inst) = model.instances.iter_mut().find(|i| &i.name == member) {
                inst.sync_group = Some(group.name.clone());
            }
        }
    }
    model
}

fn build_instance(name: String, children: &[Node]) -> ConfiguredInstance {
    let mut inst = ConfiguredInstance { name, ..Default::default() };
    for node in children {
        match node {
            Node::Line(tokens) => match tokens.first().map(String::as_str) {
                Some("state") => inst.state = tokens.get(1).cloned(),
                Some("interface") => inst.interface = tokens.get(1).cloned(),
                Some("virtual_router_id") => {
                    inst.virtual_router_id = tokens.get(1).and_then(|s| s.parse().ok());
                }
                Some("priority") => {
                    inst.priority = tokens.get(1).and_then(|s| s.parse().ok());
                }
                Some("advert_int") => inst.advert_int = tokens.get(1).cloned(),
                Some("nopreempt") => inst.nopreempt = true,
                _ => {}
            },
            Node::Block { header, children } => match header.first().map(String::as_str) {
                Some("virtual_ipaddress") | Some("virtual_ipaddress_excluded") => {
                    for c in children {
                        if let Node::Line(tokens) = c {
                            inst.virtual_ips.push(tokens.join(" "));
                        }
                    }
                }
                Some("authentication") => {
                    for c in children {
                        if let Node::Line(tokens) = c {
                            if tokens.first().map(String::as_str) == Some("auth_type") {
                                inst.auth_type = tokens.get(1).cloned();
                            }
                        }
                    }
                }
                Some("unicast_peer") => {
                    for c in children {
                        if let Node::Line(tokens) = c {
                            inst.unicast_peers.push(tokens.join(" "));
                        }
                    }
                }
                Some("track_interface") => {
                    for c in children {
                        if let Node::Line(tokens) = c {
                            if let Some(first) = tokens.first() {
                                inst.track_interfaces.push(first.clone());
                            }
                        }
                    }
                }
                Some("track_script") => {
                    for c in children {
                        if let Node::Line(tokens) = c {
                            if let Some(first) = tokens.first() {
                                inst.track_scripts.push(first.clone());
                            }
                        }
                    }
                }
                _ => {}
            },
        }
    }
    inst
}

fn build_sync_group(name: String, children: &[Node]) -> ConfiguredSyncGroup {
    let mut group = ConfiguredSyncGroup { name, ..Default::default() };
    for node in children {
        if let Node::Block { header, children } = node {
            if header.first().map(String::as_str) == Some("group") {
                for c in children {
                    if let Node::Line(tokens) = c {
                        if let Some(first) = tokens.first() {
                            group.members.push(first.clone());
                        }
                    }
                }
            }
        }
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_temp(dir: &tempfile::TempDir, name: &str, contents: &str) -> PathBuf {
        let path = dir.path().join(name);
        let mut f = fs::File::create(&path).unwrap();
        write!(f, "{}", contents).unwrap();
        path
    }

    #[test]
    fn parses_basic_instance() {
        let conf = r#"
! Comment line
global_defs {
    router_id LVS_1
}

vrrp_instance VI_1 {
    state MASTER
    interface eth0
    virtual_router_id 51
    priority 150
    advert_int 1
    authentication {
        auth_type PASS
        auth_pass 1111
    }
    virtual_ipaddress {
        192.168.1.100/24
        192.168.1.101/24 dev eth1 label eth0:1
    }
}
"#;
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "basic.conf", conf);
        let model = parse_config_file(&path).unwrap();
        assert_eq!(model.instances.len(), 1);
        let vi = &model.instances[0];
        assert_eq!(vi.name, "VI_1");
        assert_eq!(vi.state.as_deref(), Some("MASTER"));
        assert_eq!(vi.interface.as_deref(), Some("eth0"));
        assert_eq!(vi.virtual_router_id, Some(51));
        assert_eq!(vi.priority, Some(150));
        assert_eq!(vi.auth_type.as_deref(), Some("PASS"));
        assert_eq!(vi.virtual_ips.len(), 2);
        assert_eq!(vi.virtual_ips[0], "192.168.1.100/24");
    }

    #[test]
    fn parses_unicast_peers() {
        let conf = r#"
vrrp_instance VI_1 {
    state MASTER
    interface eth0
    virtual_router_id 51
    priority 150
    unicast_src_ip 10.0.0.1
    unicast_peer {
        10.0.0.2
        10.0.0.3
    }
}
"#;
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "unicast.conf", conf);
        let model = parse_config_file(&path).unwrap();
        assert_eq!(model.instances[0].unicast_peers, vec!["10.0.0.2", "10.0.0.3"]);
    }

    #[test]
    fn parses_sync_group_and_backfills_membership() {
        let conf = r#"
vrrp_sync_group VG_1 {
    group {
        VI_1
        VI_2
    }
}
vrrp_instance VI_1 {
    state MASTER
    interface eth0
    virtual_router_id 51
    priority 150
}
vrrp_instance VI_2 {
    state BACKUP
    interface eth1
    virtual_router_id 52
    priority 100
}
"#;
        let dir = tempfile::tempdir().unwrap();
        let path = write_temp(&dir, "sync.conf", conf);
        let model = parse_config_file(&path).unwrap();
        assert_eq!(model.sync_groups.len(), 1);
        assert_eq!(model.sync_groups[0].members, vec!["VI_1", "VI_2"]);
        assert_eq!(model.instance("VI_1").unwrap().sync_group.as_deref(), Some("VG_1"));
        assert_eq!(model.instance("VI_2").unwrap().sync_group.as_deref(), Some("VG_1"));
    }
}
