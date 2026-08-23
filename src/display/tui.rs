use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState};
use ratatui::Frame;

use crate::gather::{gather, GatherOptions};
use crate::model::{Instance, MergedModel};
use crate::runtime::{address_of, VrrpState};

pub fn run(conf_path: &std::path::Path, pid_file: Option<&std::path::Path>, interval: Duration) -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run_loop(&mut terminal, conf_path, pid_file, interval);
    ratatui::restore();
    result
}

fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    conf_path: &std::path::Path,
    pid_file: Option<&std::path::Path>,
    interval: Duration,
) -> Result<()> {
    let mut state = TableState::default();
    let mut model = gather(GatherOptions { conf_path, pid_file, skip_signal: false, config_only: false });
    let mut last_refresh = Instant::now();

    loop {
        terminal.draw(|frame| draw(frame, &model, &mut state, last_refresh))?;

        let timeout = interval.saturating_sub(last_refresh.elapsed());
        if event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                        KeyCode::Char('r') => {
                            model = gather(GatherOptions { conf_path, pid_file, skip_signal: false, config_only: false });
                            last_refresh = Instant::now();
                        }
                        KeyCode::Down | KeyCode::Char('j') => select(&mut state, &model, 1),
                        KeyCode::Up | KeyCode::Char('k') => select(&mut state, &model, -1),
                        _ => {}
                    }
                }
            }
        }

        if last_refresh.elapsed() >= interval {
            model = gather(GatherOptions { conf_path, pid_file, skip_signal: false, config_only: false });
            last_refresh = Instant::now();
        }
    }
}

fn select(state: &mut TableState, model: &MergedModel, delta: i32) {
    if model.instances.is_empty() {
        return;
    }
    let len = model.instances.len() as i32;
    let cur = state.selected().map(|s| s as i32).unwrap_or(0);
    let next = (cur + delta).rem_euclid(len);
    state.select(Some(next as usize));
}

fn draw(frame: &mut Frame, model: &MergedModel, state: &mut TableState, last_refresh: Instant) {
    let area = frame.area();
    let [header_area, table_area, footer_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(3), Constraint::Length(1)]).areas(area);

    let header_text = format!(
        "keepalive-status — source: {} — last refresh: {:.1}s ago",
        model.source,
        last_refresh.elapsed().as_secs_f32()
    );
    frame.render_widget(Paragraph::new(Line::from(header_text)), header_area);

    let mut instances: Vec<&Instance> = model.instances.iter().collect();
    instances.sort_by(|a, b| a.name.cmp(&b.name));

    let header = Row::new(vec!["INSTANCE", "IFACE", "VRID", "STATE (cfg/live)", "PRIO (cfg/eff)", "VIPS", "PEERS"])
        .style(Style::default().add_modifier(Modifier::BOLD));

    let rows: Vec<Row> = instances
        .iter()
        .map(|inst| {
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
                .map(|l| l.virtual_ips.iter().map(|v| v.split_whitespace().next().unwrap_or(v).to_string()).collect())
                .filter(|v: &Vec<String>| !v.is_empty())
                .or_else(|| {
                    inst.configured
                        .as_ref()
                        .map(|c| c.virtual_ips.iter().map(|v| v.split_whitespace().next().unwrap_or(v).to_string()).collect())
                })
                .unwrap_or_default();
            let peers: Vec<String> = inst.group_peers().iter().map(|p| address_of(p).to_string()).collect();

            let state_color = match live_state {
                Some(VrrpState::Master) => Color::Green,
                Some(VrrpState::Backup) => Color::Yellow,
                Some(VrrpState::Fault) => Color::Red,
                _ => Color::Gray,
            };

            Row::new(vec![
                Cell::new(inst.name.clone()),
                Cell::new(iface),
                Cell::new(vrid),
                Cell::new(format!("{cfg_state} / {live_state_str}")).style(Style::default().fg(state_color)),
                Cell::new(format!("{cfg_prio} / {eff_prio}")),
                Cell::new(if vips.is_empty() { "-".to_string() } else { vips.join(", ") }),
                Cell::new(if peers.is_empty() { "-".to_string() } else { peers.join(", ") }),
            ])
        })
        .collect();

    let widths = [
        Constraint::Length(16),
        Constraint::Length(10),
        Constraint::Length(6),
        Constraint::Length(20),
        Constraint::Length(16),
        Constraint::Min(20),
        Constraint::Min(16),
    ];

    let table = Table::new(rows, widths)
        .header(header)
        .block(Block::default().borders(Borders::ALL).title("VRRP Instances"))
        .row_highlight_style(Style::default().add_modifier(Modifier::REVERSED));

    frame.render_stateful_widget(table, table_area, state);

    let footer = if model.warnings.is_empty() {
        "q/esc quit  j/k select  r refresh".to_string()
    } else {
        format!("q/esc quit  j/k select  r refresh  —  {}", model.warnings.join("; "))
    };
    frame.render_widget(Paragraph::new(Line::from(footer)), footer_area);
}
