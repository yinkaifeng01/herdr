use super::render::put_text;
use super::*;

fn render_agent_panel_with_tab_groups(
    buffer: &mut Buffer,
    area: Rect,
    endpoints: &[ClientShellEndpoint],
    active_endpoint_id: &ClientEndpointId,
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) {
    let panel_rows =
        build_tab_grouped_rows(endpoints, active_endpoint_id, config, collapsed_tab_groups);
    super::agent_sidebar::render_grouped_agent_list(
        buffer,
        area,
        &panel_rows,
        config,
        agent_scroll,
        hits,
        |row| row.agent.rows.len(),
        |buffer, rect, row, hits| render_endpoint_agent_row(buffer, rect, row, config, hits),
    );
}

fn render_endpoint_agent_row(
    buffer: &mut Buffer,
    rect: Rect,
    row: &EndpointAgentRow,
    config: &ClientShellConfig,
    hits: &mut ShellHitMap,
) {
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
}

type EndpointPanelRow = super::agent_sidebar::TabGrouped<EndpointAgentRow>;

fn build_tab_grouped_rows(
    endpoints: &[ClientShellEndpoint],
    active_endpoint_id: &ClientEndpointId,
    config: &ClientShellConfig,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) -> Vec<EndpointPanelRow> {
    let items = super::aggregate_navigation::aggregate_agent_rows(
        endpoints,
        active_endpoint_id,
        config.agent_panel_sort,
    )
    .into_iter()
    .filter_map(|row| {
        let snapshot = row.endpoint.snapshot;
        let info = super::agent_sidebar::tab_group_info(
            snapshot,
            row.agent,
            Some(row.endpoint.label),
            &format!("{:?}", row.endpoint.endpoint_id),
            config.agent_panel_sort,
        )?;
        let mut agent = super::agent_sidebar::agent_row_with_context(
            snapshot,
            &row.agent.pane_id,
            config,
            Some(row.endpoint.label),
            true,
        )?;
        agent.focused &= row.endpoint.endpoint_id == active_endpoint_id;
        Some((
            info,
            EndpointAgentRow {
                endpoint_id: row.endpoint.endpoint_id.clone(),
                machine_label: row.endpoint.label.to_owned(),
                stale: row.endpoint.stale(),
                agent,
            },
        ))
    });
    super::agent_sidebar::group_rows_by_tab(
        items,
        |row| super::agent_sidebar::GroupItemSummary {
            stale: row.stale,
            ..row.agent.group_summary()
        },
        collapsed_tab_groups,
    )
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
            |buffer, rect, row, hits| render_endpoint_agent_row(buffer, rect, row, config, hits),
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
        let (target, heights) = if self.config.agent_panel_group_by_tab {
            let rows = build_tab_grouped_rows(
                &self.endpoints,
                &self.active_endpoint_id,
                &self.config,
                &self.collapsed_tab_groups,
            );
            let Some(target) = rows.iter().position(|row| {
                matches!(row, super::agent_sidebar::TabGrouped::Item(row)
                    if &row.endpoint_id == endpoint_id && row.agent.pane_id == pane_id)
            }) else {
                return;
            };
            let heights = rows
                .iter()
                .map(|row| match row {
                    super::agent_sidebar::TabGrouped::Header(_) => 1,
                    super::agent_sidebar::TabGrouped::Item(row) => {
                        row.agent.rows.len().max(1).min(u16::MAX as usize) as u16
                    }
                })
                .collect::<Vec<_>>();
            (target, heights)
        } else {
            let rows = agent_rows(&self.endpoints, &self.active_endpoint_id, &self.config);
            let Some(target) = rows.iter().position(|row| {
                &row.endpoint_id == endpoint_id && row.agent.pane_id == pane_id
            }) else {
                return;
            };
            let heights = rows
                .iter()
                .map(|row| row.agent.rows.len().max(1).min(u16::MAX as usize) as u16)
                .collect::<Vec<_>>();
            (target, heights)
        };
        let mut gaps = vec![self.config.agents.row_gap; heights.len()];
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
    let omit_prefix = super::agent_sidebar::compact_agent_rows(config);
    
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
