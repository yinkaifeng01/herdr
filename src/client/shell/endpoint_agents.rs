use super::render::put_text;
use super::*;

// Tab grouping support for multi-endpoint view - FULL implementation
pub(super) fn render_agent_panel_with_tab_groups(
    buffer: &mut Buffer,
    area: Rect,
    endpoints: &[ClientShellEndpoint],
    active_endpoint_id: &ClientEndpointId,
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) {
    let panel_rows = build_tab_grouped_rows(endpoints, active_endpoint_id, config, collapsed_tab_groups);
    
    if panel_rows.is_empty() {
        return;
    }

    let body = Rect::new(
        area.x,
        area.y.saturating_add(2),
        area.width,
        area.height.saturating_sub(2),
    );

    if body.height == 0 {
        return;
    }

    // Calculate row heights
    let row_heights: Vec<u16> = panel_rows
        .iter()
        .map(|row| match row {
            EndpointPanelRow::TabGroupHeader(_) => 1,
            EndpointPanelRow::Agent(row) => row.agent.rows.len().max(1) as u16,
        })
        .collect();

    let gaps: Vec<u16> = (0..panel_rows.len())
        .map(|index| {
            if index + 1 < panel_rows.len() {
                config.agents.row_gap
            } else {
                0
            }
        })
        .collect();

    let metrics = super::scroll::list_scroll_metrics(&row_heights, &gaps, body.height, *agent_scroll);
    hits.agent_max_scroll = metrics.max_offset_from_bottom;
    hits.agent_scroll_metrics = Some(metrics);
    *agent_scroll = metrics
        .max_offset_from_bottom
        .saturating_sub(metrics.offset_from_bottom);

    let mut y = body.y;
    for (index, row) in panel_rows.iter().enumerate().skip(*agent_scroll) {
        if y >= body.bottom() {
            break;
        }

        let row_height = row_heights[index];
        let rect = Rect::new(body.x, y, body.width, row_height);

        match row {
            EndpointPanelRow::TabGroupHeader(header) => {
                super::agent_sidebar::render_tab_group_header(buffer, rect, header, config);
            }
            EndpointPanelRow::Agent(endpoint_row) => {
                super::agent_sidebar::render_agent_row(buffer, rect, &endpoint_row.agent, config);
                if endpoint_row.stale {
                    buffer.set_style(
                        rect,
                        Style::default()
                            .fg(config.palette.overlay0)
                            .add_modifier(Modifier::DIM),
                    );
                }
                hits.endpoint_agents.push((rect, endpoint_row.endpoint_id.clone(), endpoint_row.agent.pane_id.clone()));
            }
        }

        y = y.saturating_add(row_height).saturating_add(gaps[index]);
    }

    let show_scrollbar = metrics.max_offset_from_bottom > 0 && body.width > 1;
    if show_scrollbar {
        let track = Rect::new(body.right().saturating_sub(1), body.y, 1, body.height);
        hits.agent_scrollbar = track;
        super::scroll::render_list_scrollbar(buffer, track, metrics, &config.palette);
    }
}

enum EndpointPanelRow {
    TabGroupHeader(super::agent_sidebar::TabGroupHeader),
    Agent(EndpointAgentRow),
}

fn build_tab_grouped_rows(
    endpoints: &[ClientShellEndpoint],
    active_endpoint_id: &ClientEndpointId,
    config: &ClientShellConfig,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) -> Vec<EndpointPanelRow> {
    // In CurrentSpace mode, omit redundant machine/workspace prefixes from rows
    let omit_prefix = config.agent_panel_sort == crate::config::AgentPanelSortConfig::CurrentSpace;
    
    // Build rendered agent rows first
    let mut rendered_rows = endpoints
        .iter()
        .filter_map(|endpoint| {
            endpoint.snapshot.as_deref().map(|snapshot| {
                snapshot
                    .agents
                    .iter()
                    .filter_map(|agent| {
                        super::agent_sidebar::agent_row_with_context(
                            snapshot,
                            &agent.pane_id,
                            config,
                            Some(&endpoint.label),
                            omit_prefix,
                        )
                    })
                    .map(|agent| ((endpoint.endpoint_id.clone(), agent.pane_id.clone()), agent))
                    .collect::<Vec<_>>()
            })
        })
        .flatten()
        .collect::<std::collections::HashMap<_, _>>();

    // Get ordered rows from aggregation
    let aggregate_rows = super::aggregate_navigation::aggregate_agent_rows(
        endpoints,
        active_endpoint_id,
        config.agent_panel_sort,
    );

    // Group by tab
    let mut panel_rows = Vec::new();
    let mut current_tab_key: Option<String> = None;
    let mut tab_agents: Vec<EndpointAgentRow> = Vec::new();
    let mut tab_workspace = String::new();
    let mut tab_label = String::new();
    let mut tab_status = crate::api::schema::AgentStatus::Idle;

    for agg_row in aggregate_rows {
        let key = (agg_row.endpoint.endpoint_id.clone(), agg_row.agent.pane_id.clone());
        let Some(mut agent_row) = rendered_rows.remove(&key) else {
            continue;
        };
        agent_row.focused &= agg_row.endpoint.endpoint_id == active_endpoint_id;

        // Build tab group key
        let workspace = agg_row.endpoint.snapshot.workspaces
            .iter()
            .find(|ws| ws.workspace_id == agg_row.agent.workspace_id);
        
        let tab = agg_row.endpoint.snapshot.tabs
            .iter()
            .find(|t| t.tab_id == agg_row.agent.tab_id);
        
        let Some(workspace) = workspace else { continue; };
        
        let tab_count = agg_row.endpoint.snapshot.tabs
            .iter()
            .filter(|t| t.workspace_id == agg_row.agent.workspace_id)
            .count();
        
        let tab_name = tab.filter(|t| tab_count > 1 || t.custom_label).map(|t| t.label.as_str()).unwrap_or("");
        
        let machine_prefix = if agg_row.endpoint.endpoint_id.is_local() {
            String::new()
        } else {
            format!("{} · ", agg_row.endpoint.label)
        };
        
        let tab_key = format!(
            "{}{}{}",
            machine_prefix,
            workspace.label,
            if !tab_name.is_empty() { format!(" · {}", tab_name) } else { String::new() }
        );

        if current_tab_key.as_ref() != Some(&tab_key) {
            // Flush previous group
            if let Some(key) = current_tab_key.take() {
                let collapsed = collapsed_tab_groups.contains(&key);
                panel_rows.push(EndpointPanelRow::TabGroupHeader(super::agent_sidebar::TabGroupHeader {
                    tab_group_key: key,
                    workspace: tab_workspace.clone(),
                    tab: tab_label.clone(),
                    agent_count: tab_agents.len(),
                    status: tab_status,
                    collapsed,
                }));
                if !collapsed {
                    panel_rows.extend(tab_agents.drain(..).map(EndpointPanelRow::Agent));
                } else {
                    tab_agents.clear();
                }
            }
            current_tab_key = Some(tab_key.clone());
            tab_workspace = workspace.label.clone();
            tab_label = tab_name.to_string();
            tab_status = agg_row.agent.agent_status;
        }

        tab_status = highest_priority_status(tab_status, agent_row.status);
        tab_agents.push(EndpointAgentRow {
            endpoint_id: agg_row.endpoint.endpoint_id.clone(),
            machine_label: agg_row.endpoint.label.to_owned(),
            stale: agg_row.endpoint.stale(),
            agent: agent_row,
        });
    }

    // Flush final group
    if let Some(key) = current_tab_key {
        let collapsed = collapsed_tab_groups.contains(&key);
        panel_rows.push(EndpointPanelRow::TabGroupHeader(super::agent_sidebar::TabGroupHeader {
            tab_group_key: key,
            workspace: tab_workspace,
            tab: tab_label,
            agent_count: tab_agents.len(),
            status: tab_status,
            collapsed,
        }));
        if !collapsed {
            panel_rows.extend(tab_agents.into_iter().map(EndpointPanelRow::Agent));
        }
    }

    panel_rows
}

fn highest_priority_status(
    a: crate::api::schema::AgentStatus,
    b: crate::api::schema::AgentStatus,
) -> crate::api::schema::AgentStatus {
    use crate::api::schema::AgentStatus;
    let priority = |s: AgentStatus| -> u8 {
        match s {
            AgentStatus::Blocked => 4,
            AgentStatus::Working => 3,
            AgentStatus::Idle => 2,
            AgentStatus::Unknown | AgentStatus::Done => 1,
        }
    };
    if priority(a) >= priority(b) { a } else { b }
}

pub(super) fn render_collapsed(
    buffer: &mut Buffer,
    area: Rect,
    endpoints: &[ClientShellEndpoint],
    active_endpoint_id: &ClientEndpointId,
    config: &ClientShellConfig,
    hits: &mut ShellHitMap,
) {
    let rows = agent_rows(endpoints, active_endpoint_id, config);
    for (index, row) in rows.into_iter().take(area.height as usize).enumerate() {
        let rect = Rect::new(area.x, area.y + index as u16, area.width, 1);
        if row.agent.focused {
            buffer.set_style(rect, Style::default().bg(config.palette.active_row_bg));
        }
        let initial = row.machine_label.chars().next().unwrap_or('?');
        put_text(
            buffer,
            rect.x,
            rect.y,
            rect.width,
            &format!(
                "{initial}{}",
                status_icon(row.agent.status, config.status_indicators)
            ),
            Style::default()
                .fg(if row.stale {
                    config.palette.overlay0
                } else {
                    status_color(row.agent.status, &config.palette)
                })
                .add_modifier(if row.stale {
                    Modifier::DIM
                } else {
                    Modifier::empty()
                }),
        );
        hits.endpoint_agents
            .push((rect, row.endpoint_id, row.agent.pane_id));
    }
}

pub(super) fn render_expanded(
    buffer: &mut Buffer,
    area: Rect,
    agent_view_label: Option<&str>,
    endpoints: &[ClientShellEndpoint],
    active_endpoint_id: &ClientEndpointId,
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) {
    if !super::agent_sidebar::render_agent_panel_header(
        buffer,
        area,
        agent_view_label,
        config,
        hits,
    ) {
        return;
    }
    
    // Support tab grouping for multi-endpoint view
    if config.agent_panel_group_by_tab && agent_view_label.is_none() {
        render_agent_panel_with_tab_groups(
            buffer,
            area,
            endpoints,
            active_endpoint_id,
            config,
            agent_scroll,
            hits,
            collapsed_tab_groups,
        );
    } else {

        let rows = agent_rows(endpoints, active_endpoint_id, config);
        super::agent_sidebar::render_agent_list(
            buffer,
            area,
            &rows,
            agent_view_label.map(|_| " no matching agents"),
            config,
            agent_scroll,
            hits,
            |row| row.agent.rows.len(),
            |buffer, rect, row, hits| {
                super::agent_sidebar::render_agent_row(buffer, rect, &row.agent, config);
                if row.stale {
                    buffer.set_style(
                        rect,
                        Style::default()
                            .fg(config.palette.overlay0)
                            .add_modifier(Modifier::DIM),
                    );
                }
                hits.endpoint_agents
                    .push((rect, row.endpoint_id.clone(), row.agent.pane_id.clone()));
            },
        );
    }
}

impl ClientShellState {
    pub(super) fn reveal_endpoint_agent(
        &mut self,
        endpoint_id: &ClientEndpointId,
        pane_id: &str,
        body_height: u16,
    ) {
        if body_height == 0 {
            return;
        }
        let rows = agent_rows(&self.endpoints, &self.active_endpoint_id, &self.config);
        let Some(target) = rows
            .iter()
            .position(|row| &row.endpoint_id == endpoint_id && row.agent.pane_id == pane_id)
        else {
            return;
        };
        let heights = rows
            .iter()
            .map(|row| row.agent.rows.len().max(1).min(u16::MAX as usize) as u16)
            .collect::<Vec<_>>();
        let mut gaps = vec![self.config.agents.row_gap; rows.len()];
        if let Some(last) = gaps.last_mut() {
            *last = 0;
        }
        self.agent_scroll = super::scroll::list_scroll_start_to_reveal(
            &heights,
            &gaps,
            body_height,
            self.agent_scroll,
            target,
        );
    }
}

struct EndpointAgentRow {
    endpoint_id: ClientEndpointId,
    machine_label: String,
    stale: bool,
    agent: super::agent_sidebar::AgentRow,
}

fn agent_rows(
    endpoints: &[ClientShellEndpoint],
    active_endpoint_id: &ClientEndpointId,
    config: &ClientShellConfig,
) -> Vec<EndpointAgentRow> {
    // In CurrentSpace mode, omit redundant machine/workspace prefixes from rows
    let omit_prefix = config.agent_panel_sort == crate::config::AgentPanelSortConfig::CurrentSpace;
    
    let mut rendered_rows = endpoints
        .iter()
        .filter_map(|endpoint| {
            endpoint.snapshot.as_deref().map(|snapshot| {
                snapshot
                    .agents
                    .iter()
                    .filter_map(|agent| {
                        super::agent_sidebar::agent_row_with_context(
                            snapshot,
                            &agent.pane_id,
                            config,
                            Some(&endpoint.label),
                            omit_prefix,
                        )
                    })
                    .map(|agent| ((endpoint.endpoint_id.clone(), agent.pane_id.clone()), agent))
                    .collect::<Vec<_>>()
            })
        })
        .flatten()
        .collect::<HashMap<_, _>>();

    super::aggregate_navigation::aggregate_agent_rows(
        endpoints,
        active_endpoint_id,
        config.agent_panel_sort,
    )
    .into_iter()
    .filter_map(|row| {
        let key = (row.endpoint.endpoint_id.clone(), row.agent.pane_id.clone());
        let mut agent = rendered_rows.remove(&key)?;
        agent.focused &= row.endpoint.endpoint_id == active_endpoint_id;
        Some(EndpointAgentRow {
            endpoint_id: row.endpoint.endpoint_id.clone(),
            machine_label: row.endpoint.label.to_owned(),
            stale: row.endpoint.stale(),
            agent,
        })
    })
    .collect()
}
