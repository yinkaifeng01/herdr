use std::collections::HashMap;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
    text::Line,
    widgets::{Paragraph, Widget},
};

use super::*;

pub(super) struct AgentRow {
    pub(super) pane_id: String,
    pub(super) workspace_label: String,
    pub(super) machine: Option<String>,
    pub(super) agent_kind: Option<String>,
    pub(super) status: crate::api::schema::AgentStatus,
    pub(super) focused: bool,
    pub(super) rows: Vec<Vec<crate::ui::ResolvedToken>>,
}

pub(super) struct TabGroupHeader {
    pub(super) tab_group_key: String,
    pub(super) workspace: String,
    pub(super) tab: String,
    pub(super) agent_count: usize,
    pub(super) status: crate::api::schema::AgentStatus,
    pub(super) collapsed: bool,
}

pub(super) enum AgentPanelRow {
    TabGroupHeader(TabGroupHeader),
    Agent(AgentRow),
}

pub(super) fn ordered_agent_pane_ids(
    snapshot: &ClientShellSnapshot,
    sort: crate::config::AgentPanelSortConfig,
) -> Vec<String> {
    if snapshot.agent_view_label.is_some() {
        return snapshot
            .agent_order
            .iter()
            .filter(|pane_id| {
                snapshot
                    .agents
                    .iter()
                    .any(|agent| agent.pane_id == pane_id.as_str())
            })
            .cloned()
            .collect();
    }
    let mut agents = snapshot.agents.iter().collect::<Vec<_>>();
    
    // Filter by current workspace if in CurrentSpace mode
    if sort == crate::config::AgentPanelSortConfig::CurrentSpace {
        if let Some(focused_ws) = snapshot.focused_workspace_id.as_deref() {
            agents.retain(|agent| agent.workspace_id == focused_ws);
        } else {
            // No focused workspace, return empty list
            return Vec::new();
        }
    }
    
    if sort == crate::config::AgentPanelSortConfig::Priority {
        agents.sort_by_key(|agent| {
            (
                std::cmp::Reverse(status_priority(agent.agent_status)),
                std::cmp::Reverse(agent.state_change_seq),
            )
        });
    }
    agents
        .into_iter()
        .map(|agent| agent.pane_id.clone())
        .collect()
}

pub(super) fn render_agent_panel(
    buffer: &mut Buffer,
    area: Rect,
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) {
    if !render_agent_panel_header(
        buffer,
        area,
        snapshot.agent_view_label.as_deref(),
        config,
        hits,
    ) {
        return;
    }

    // Use tab grouping if enabled, otherwise fall back to flat list
    if config.agent_panel_group_by_tab && snapshot.agent_view_label.is_none() {
        render_agent_panel_with_tab_groups(
            buffer,
            area,
            snapshot,
            config,
            agent_scroll,
            hits,
            collapsed_tab_groups,
        );
    } else {
        let rows = agent_rows(snapshot, config, None);
        render_agent_list(
            buffer,
            area,
            &rows,
            snapshot
                .agent_view_label
                .as_ref()
                .map(|_| " no matching agents"),
            config,
            agent_scroll,
            hits,
            |row| row.rows.len(),
            |buffer, rect, row, hits| {
                hits.agents.push((rect, row.pane_id.clone()));
                render_agent_row(buffer, rect, row, config);
            },
        );
    }
}

fn render_agent_panel_with_tab_groups(
    buffer: &mut Buffer,
    area: Rect,
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) {
    let panel_rows = agent_panel_rows(snapshot, config, None, collapsed_tab_groups);
    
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
            AgentPanelRow::TabGroupHeader(_) => 1,
            AgentPanelRow::Agent(agent_row) => agent_row.rows.len() as u16,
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

    let show_scrollbar = metrics.max_offset_from_bottom > 0 && body.width > 1;
    let content_width = body.width.saturating_sub(u16::from(show_scrollbar));

    let mut y = body.y;
    for (index, row) in panel_rows.iter().enumerate().skip(*agent_scroll) {
        let height = row_heights[index].min(body.height);
        if y.saturating_add(height) > body.bottom() {
            break;
        }
        let rect = Rect::new(body.x, y, content_width, height);

        match row {
            AgentPanelRow::TabGroupHeader(header) => {
                hits.agents.push((rect, header.tab_group_key.clone()));
                render_tab_group_header(buffer, rect, header, config);
            }
            AgentPanelRow::Agent(agent_row) => {
                hits.agents.push((rect, agent_row.pane_id.clone()));
                render_agent_row(buffer, rect, agent_row, config);
            }
        }

        y = y
            .saturating_add(height)
            .saturating_add(if index + 1 < panel_rows.len() {
                config.agents.row_gap
            } else {
                0
            });
    }

    if show_scrollbar {
        let track = Rect::new(body.right().saturating_sub(1), body.y, 1, body.height);
        hits.agent_scrollbar = track;
        super::scroll::render_list_scrollbar(buffer, track, metrics, &config.palette);
    }
}

pub(super) fn render_tab_group_header(
    buffer: &mut Buffer,
    rect: Rect,
    header: &TabGroupHeader,
    config: &ClientShellConfig,
) {
    if rect.width == 0 {
        return;
    }

    let status_icon = status_icon(header.status, config.status_indicators);
    let collapse_icon = if header.collapsed { "▶" } else { "▼" };
    let tab_name = if !header.tab.is_empty() {
        &header.tab
    } else {
        &header.workspace
    };
    
    // Build parts with display-width-aware sizing
    let prefix = format!("{} {} ", collapse_icon, status_icon);
    let suffix = format!(" ({})", header.agent_count);
    let prefix_width = super::render::display_width(&prefix);
    let suffix_width = super::render::display_width(&suffix);
    
    // Calculate available width for tab name using display width
    let available_for_name = rect.width.saturating_sub(prefix_width as u16 + suffix_width as u16);
    
    // Truncate tab name to fit available width, respecting CJK character widths
    let mut tab_name_display = String::new();
    let mut width = 0;
    for ch in tab_name.chars() {
        let ch_width = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1);
        if width + ch_width > available_for_name as usize {
            break;
        }
        tab_name_display.push(ch);
        width += ch_width;
    }
    
    let header_text = format!("{}{}{}", prefix, tab_name_display, suffix);

    put_text(
        buffer,
        rect.x,
        rect.y,
        rect.width,
        &header_text,
        Style::default()
            .fg(config.palette.overlay1)
            .add_modifier(Modifier::BOLD),
    );
}

pub(super) fn render_agent_panel_header(
    buffer: &mut Buffer,
    area: Rect,
    agent_view_label: Option<&str>,
    config: &ClientShellConfig,
    hits: &mut ShellHitMap,
) -> bool {
    if area.height == 0 {
        return false;
    }
    put_text(
        buffer,
        area.x,
        area.y,
        area.width,
        &"─".repeat(area.width as usize),
        Style::default().fg(config.palette.surface_dim),
    );
    if area.height < 2 {
        return false;
    }
    put_text(
        buffer,
        area.x,
        area.y + 1,
        area.width,
        " agents",
        Style::default()
            .fg(config.palette.overlay0)
            .add_modifier(Modifier::BOLD),
    );
    let sort_label = agent_view_label.unwrap_or(match config.agent_panel_sort {
        crate::config::AgentPanelSortConfig::Spaces => "grouped",
        crate::config::AgentPanelSortConfig::Priority => "priority",
        crate::config::AgentPanelSortConfig::CurrentSpace => "current",
    });
    let sort_width = display_width(sort_label).min(area.width as usize) as u16;
    let sort_rect = Rect::new(
        area.right().saturating_sub(sort_width),
        area.y + 1,
        sort_width,
        1,
    );
    hits.agent_sort_toggle = if config.mouse_capture && agent_view_label.is_none() {
        sort_rect
    } else {
        Rect::default()
    };
    put_text(
        buffer,
        sort_rect.x,
        sort_rect.y,
        sort_rect.width,
        sort_label,
        Style::default()
            .fg(if agent_view_label.is_some() {
                config.palette.accent
            } else {
                config.palette.overlay0
            })
            .add_modifier(Modifier::BOLD),
    );
    true
}

pub(super) fn render_agent_list<T>(
    buffer: &mut Buffer,
    area: Rect,
    rows: &[T],
    empty_message: Option<&str>,
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    row_lines: impl Fn(&T) -> usize,
    mut render_row: impl FnMut(&mut Buffer, Rect, &T, &mut ShellHitMap),
) {
    let body = Rect::new(
        area.x,
        area.y.saturating_add(3),
        area.width,
        area.height.saturating_sub(3),
    );
    hits.agent_body = body;
    if body.is_empty() || rows.is_empty() {
        *agent_scroll = 0;
        if let Some(message) = empty_message.filter(|_| !body.is_empty()) {
            put_text(
                buffer,
                body.x,
                body.y,
                body.width,
                message,
                Style::default()
                    .fg(config.palette.overlay0)
                    .add_modifier(Modifier::DIM),
            );
        }
        return;
    }

    let row_heights = rows
        .iter()
        .map(|row| row_lines(row).max(1).min(u16::MAX as usize) as u16)
        .collect::<Vec<_>>();
    let gaps = rows
        .iter()
        .enumerate()
        .map(|(index, _)| {
            if index + 1 < rows.len() {
                config.agents.row_gap
            } else {
                0
            }
        })
        .collect::<Vec<_>>();
    let metrics =
        super::scroll::list_scroll_metrics(&row_heights, &gaps, body.height, *agent_scroll);
    hits.agent_max_scroll = metrics.max_offset_from_bottom;
    hits.agent_scroll_metrics = Some(metrics);
    *agent_scroll = metrics
        .max_offset_from_bottom
        .saturating_sub(metrics.offset_from_bottom);
    let show_scrollbar = metrics.max_offset_from_bottom > 0 && body.width > 1;
    let content_width = body.width.saturating_sub(u16::from(show_scrollbar));
    let mut y = body.y;
    for (index, row) in rows.iter().enumerate().skip(*agent_scroll) {
        let height = row_heights[index].min(body.height);
        if y.saturating_add(height) > body.bottom() {
            break;
        }
        let rect = Rect::new(body.x, y, content_width, height);
        render_row(buffer, rect, row, hits);
        y = y
            .saturating_add(height)
            .saturating_add(if index + 1 < rows.len() {
                config.agents.row_gap
            } else {
                0
            });
    }

    if show_scrollbar {
        let track = Rect::new(body.right().saturating_sub(1), body.y, 1, body.height);
        hits.agent_scrollbar = track;
        super::scroll::render_list_scrollbar(buffer, track, metrics, &config.palette);
    }
}

pub(super) fn agent_rows(
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    machine: Option<&str>,
) -> Vec<AgentRow> {
    ordered_agent_pane_ids(snapshot, config.agent_panel_sort)
        .into_iter()
        .filter_map(|pane_id| agent_row(snapshot, &pane_id, config, machine))
        .collect()
}

pub(super) fn agent_panel_rows(
    snapshot: &ClientShellSnapshot,
    config: &ClientShellConfig,
    machine: Option<&str>,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) -> Vec<AgentPanelRow> {
    if !config.agent_panel_group_by_tab {
        return agent_rows(snapshot, config, machine)
            .into_iter()
            .map(AgentPanelRow::Agent)
            .collect();
    }

    let pane_ids = ordered_agent_pane_ids(snapshot, config.agent_panel_sort);
    let mut rows = Vec::new();
    let mut current_tab_key: Option<String> = None;
    let mut tab_agents: Vec<AgentRow> = Vec::new();
    let mut tab_workspace = String::new();
    let mut tab_label = String::new();
    let mut tab_status = crate::api::schema::AgentStatus::Idle;

    // In tab grouping + CurrentSpace mode, omit redundant machine/workspace/tab prefixes from rows
    let omit_prefix = config.agent_panel_sort == crate::config::AgentPanelSortConfig::CurrentSpace;
    
    for pane_id in pane_ids {
        let Some(agent_data) = snapshot.agents.iter().find(|a| a.pane_id == pane_id) else {
            continue;
        };
        let Some(workspace) = snapshot.workspaces.iter().find(|w| w.workspace_id == agent_data.workspace_id) else {
            continue;
        };
        let tab = snapshot.tabs.iter().find(|t| t.tab_id == agent_data.tab_id);
        
        let tab_count = snapshot.tabs.iter().filter(|t| t.workspace_id == agent_data.workspace_id).count();
        let tab_name = tab.filter(|t| tab_count > 1 || t.custom_label).map(|t| t.label.as_str()).unwrap_or("");
        
        let tab_key = format!(
            "{}{}{}",
            machine.map(|m| format!("{} · ", m)).unwrap_or_default(),
            workspace.label,
            if !tab_name.is_empty() { format!(" · {}", tab_name) } else { String::new() }
        );

        if current_tab_key.as_ref() != Some(&tab_key) {
            if let Some(key) = current_tab_key.take() {
                let collapsed = collapsed_tab_groups.contains(&key);
                rows.push(AgentPanelRow::TabGroupHeader(TabGroupHeader {
                    tab_group_key: key.clone(),
                    workspace: tab_workspace.clone(),
                    tab: tab_label.clone(),
                    agent_count: tab_agents.len(),
                    status: tab_status,
                    collapsed,
                }));
                if !collapsed {
                    rows.extend(tab_agents.drain(..).map(AgentPanelRow::Agent));
                } else {
                    tab_agents.clear();
                }
            }
            current_tab_key = Some(tab_key.clone());
            tab_workspace = workspace.label.clone();
            tab_label = tab_name.to_string();
            tab_status = agent_data.agent_status;
        }

        if let Some(row) = agent_row_with_context(snapshot, &pane_id, config, machine, omit_prefix) {
            tab_status = highest_priority_status(tab_status, row.status);
            tab_agents.push(row);
        }
    }

    if let Some(key) = current_tab_key {
        let collapsed = collapsed_tab_groups.contains(&key);
        rows.push(AgentPanelRow::TabGroupHeader(TabGroupHeader {
            tab_group_key: key,
            workspace: tab_workspace,
            tab: tab_label,
            agent_count: tab_agents.len(),
            status: tab_status,
            collapsed,
        }));
        if !collapsed {
            rows.extend(tab_agents.into_iter().map(AgentPanelRow::Agent));
        }
    }

    rows
}

fn highest_priority_status(
    a: crate::api::schema::AgentStatus,
    b: crate::api::schema::AgentStatus,
) -> crate::api::schema::AgentStatus {
    let priority_a = status_priority(a);
    let priority_b = status_priority(b);
    if priority_a >= priority_b { a } else { b }
}

pub(super) fn agent_row(
    snapshot: &ClientShellSnapshot,
    pane_id: &str,
    config: &ClientShellConfig,
    machine: Option<&str>,
) -> Option<AgentRow> {
    agent_row_with_context(snapshot, pane_id, config, machine, false)
}

pub(super) fn agent_row_with_context(
    snapshot: &ClientShellSnapshot,
    pane_id: &str,
    config: &ClientShellConfig,
    machine: Option<&str>,
    omit_context_prefix: bool,
) -> Option<AgentRow> {
    let agent = snapshot
        .agents
        .iter()
        .find(|agent| agent.pane_id == pane_id)?;
    let workspace = snapshot
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_id == agent.workspace_id)?;
    let tab = snapshot.tabs.iter().find(|tab| tab.tab_id == agent.tab_id);
    let pane = snapshot
        .panes
        .iter()
        .find(|pane| pane.pane_id == agent.pane_id);
    let tab_count = snapshot
        .tabs
        .iter()
        .filter(|candidate| candidate.workspace_id == agent.workspace_id)
        .count();
    let tab_label = tab
        .filter(|tab| tab_count > 1 || tab.custom_label)
        .map(|tab| tab.label.as_str());
    let agent_label = agent
        .display_agent
        .as_deref()
        .or(agent.name.as_deref())
        .or(agent.agent.as_deref())
        .or(agent.title.as_deref());
    let labels = agent
        .state_labels
        .iter()
        .cloned()
        .collect::<HashMap<_, _>>();
    let tokens = agent.tokens.iter().cloned().collect::<HashMap<_, _>>();
    let state_text = labels
        .get(status_text(agent.agent_status))
        .map(String::as_str)
        .unwrap_or_else(|| sidebar_status_text(agent.agent_status));
    let canonical_agent = agent
        .agent
        .as_deref()
        .and_then(crate::detect::parse_agent_label);
    
    // In tab grouping + CurrentSpace mode, construct simplified rows: just "state_icon agent" on one line
    let rows = if omit_context_prefix {
        // Single row: state_icon + agent_name, no machine/workspace/tab
        vec![vec![
            crate::ui::ResolvedToken {
                kind: crate::ui::ResolvedTokenKind::StateIcon,
                style: Default::default(),
            },
            crate::ui::ResolvedToken {
                kind: crate::ui::ResolvedTokenKind::Agent(
                    agent_label.unwrap_or("unnamed").to_string()
                ),
                style: Default::default(),
            },
        ]]
    } else {
        crate::ui::sidebar_agent_rows(
            &config.agents,
            crate::ui::AgentTokenContext {
                machine,
                workspace: &workspace.label,
                tab: tab_label,
                pane: agent
                    .title
                    .as_deref()
                    .or_else(|| pane.and_then(|pane| pane.label.as_deref())),
                agent_label,
                terminal_title: agent.terminal_title.as_deref(),
                terminal_title_stripped: agent.terminal_title_stripped.as_deref(),
                canonical_agent,
                tokens: &tokens,
            },
            state_text,
        )
    };
    Some(AgentRow {
        pane_id: agent.pane_id.clone(),
        workspace_label: workspace.label.clone(),
        machine: machine.map(String::from),
        agent_kind: canonical_agent.map(|agent| {
            let label = crate::detect::agent_label(agent);
            // Capitalize first letter for display
            let mut chars = label.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().chain(chars).collect(),
            }
        }),
        status: agent.agent_status,
        focused: agent.focused,
        rows,
    })
}

pub(super) fn render_agent_row(
    buffer: &mut Buffer,
    rect: Rect,
    row: &AgentRow,
    config: &ClientShellConfig,
) {
    let palette = &config.palette;
    let row_style = if row.focused {
        Style::default().bg(palette.active_row_bg)
    } else {
        Style::default()
    };
    
    // Apply workspace color if configured
    let workspace_color = config.workspace_color(row.machine.as_deref(), &row.workspace_label);
    let name_fg = workspace_color.or_else(|| {
        if row.focused {
            Some(palette.text)
        } else {
            Some(palette.subtext0)
        }
    });
    let secondary_fg = workspace_color.unwrap_or(palette.overlay0);
    
    let name_style = Style::default()
        .fg(name_fg.unwrap_or(palette.subtext0))
        .add_modifier(Modifier::BOLD);
    let status_style = Style::default().fg(status_color(row.status, palette));
    let secondary = Style::default().fg(secondary_fg);
    let icon = (
        status_icon(row.status, config.status_indicators),
        Style::default().fg(status_color(row.status, palette)),
    );
    let rows = if row.rows.is_empty() {
        vec![vec![crate::ui::ResolvedToken {
            kind: crate::ui::ResolvedTokenKind::StateIcon,
            style: Default::default(),
        }]]
    } else {
        row.rows.clone()
    };
    for (index, tokens) in rows.iter().take(rect.height as usize).enumerate() {
        let indent = if index == 0 { 1 } else { 3 };
        let mut spans = vec![ratatui::text::Span::raw(" ".repeat(indent))];
        spans.extend(crate::ui::resolved_token_spans(
            tokens,
            icon,
            status_style,
            name_style,
            secondary,
            secondary,
            palette,
            rect.width.saturating_sub(indent as u16) as usize,
        ));
        
        // Show agent kind on first row after name
        if index == 0 {
            if let Some(kind) = &row.agent_kind {
                let kind_fg = workspace_color.unwrap_or(palette.overlay1);
                spans.push(ratatui::text::Span::styled(
                    format!(" · {}", kind),
                    Style::default().fg(kind_fg),
                ));
            }
        }
        
        Paragraph::new(Line::from(spans)).style(row_style).render(
            Rect::new(rect.x, rect.y + index as u16, rect.width, 1),
            buffer,
        );
    }
}

fn put_text(buffer: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    for (offset, character) in text.chars().take(width as usize).enumerate() {
        if let Some(cell) = buffer.cell_mut((x + offset as u16, y)) {
            cell.set_char(character).set_style(style);
        }
    }
}

fn display_width(text: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(text)
}

fn sidebar_status_text(status: crate::api::schema::AgentStatus) -> &'static str {
    use crate::api::schema::AgentStatus;
    match status {
        AgentStatus::Blocked => "blocked",
        AgentStatus::Done => "done",
        AgentStatus::Working => "working",
        AgentStatus::Idle | AgentStatus::Unknown => "idle",
    }
}
