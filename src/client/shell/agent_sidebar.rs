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
    /// Background tasks the agent reports; orthogonal to `status`.
    pub(super) background_tasks: Option<u32>,
    pub(super) rows: Vec<Vec<crate::ui::ResolvedToken>>,
}

impl AgentRow {
    pub(super) fn group_summary(&self) -> GroupItemSummary {
        GroupItemSummary {
            status: self.status,
            background: self.background_tasks.is_some(),
            stale: false,
        }
    }
}

pub(super) struct TabGroupHeader {
    /// Stable collapse key persisted in client preferences.
    pub(super) tab_group_key: String,
    /// Full text shown in the header (tab name, or "space · tab" outside
    /// CurrentSpace mode).
    pub(super) label: String,
    pub(super) machine: Option<String>,
    pub(super) workspace: String,
    pub(super) agent_count: usize,
    pub(super) status: crate::api::schema::AgentStatus,
    /// True when any agent in the group reports background tasks.
    pub(super) background: bool,
    /// True when every agent in the group comes from an offline endpoint;
    /// the header is dimmed like those rows.
    pub(super) stale: bool,
    pub(super) collapsed: bool,
}

/// What a tab group header summarises from each of its agents.
pub(super) struct GroupItemSummary {
    pub(super) status: crate::api::schema::AgentStatus,
    pub(super) background: bool,
    pub(super) stale: bool,
}

pub(super) enum TabGrouped<T> {
    Header(TabGroupHeader),
    Item(T),
}

pub(super) type AgentPanelRow = TabGrouped<AgentRow>;

/// Where one agent belongs in the tab-grouped panel.
pub(super) struct TabGroupInfo {
    /// Identity of the tab (endpoint, workspace id, tab id). One group per tab.
    identity: (String, String, String),
    collapse_key: String,
    label: String,
    machine: Option<String>,
    workspace: String,
}

/// `machine` is the endpoint label in the multi-machine view (None for the
/// single-endpoint view). `endpoint_key` disambiguates identical ids across
/// endpoints.
pub(super) fn tab_group_info(
    snapshot: &ClientShellSnapshot,
    agent: &crate::protocol::ClientShellAgent,
    machine: Option<&str>,
    endpoint_key: &str,
    sort: crate::config::AgentPanelSortConfig,
) -> Option<TabGroupInfo> {
    let workspace = snapshot
        .workspaces
        .iter()
        .find(|workspace| workspace.workspace_id == agent.workspace_id)?;
    let tab_label = snapshot
        .tabs
        .iter()
        .find(|tab| tab.tab_id == agent.tab_id)
        .map(|tab| tab.label.trim())
        .filter(|label| !label.is_empty())
        .unwrap_or(workspace.label.as_str());
    let collapse_key = match machine {
        Some(machine) => format!("{machine} · {} · {tab_label}", workspace.label),
        None => format!("{} · {tab_label}", workspace.label),
    };
    let label = if sort == crate::config::AgentPanelSortConfig::CurrentSpace {
        tab_label.to_string()
    } else {
        let space = match machine {
            Some(machine) if machine != "Local" => format!("{machine} · {}", workspace.label),
            _ => workspace.label.clone(),
        };
        if tab_label == workspace.label {
            space
        } else {
            format!("{space} · {tab_label}")
        }
    };
    Some(TabGroupInfo {
        identity: (
            endpoint_key.to_string(),
            agent.workspace_id.clone(),
            agent.tab_id.clone(),
        ),
        collapse_key,
        label,
        machine: machine.map(str::to_string),
        workspace: workspace.label.clone(),
    })
}

/// Group already-ordered rows by tab. Each tab yields exactly one group, placed
/// where its first agent appears in the incoming order; agents keep their
/// relative order inside the group.
pub(super) fn group_rows_by_tab<T>(
    items: impl IntoIterator<Item = (TabGroupInfo, T)>,
    summary_of: impl Fn(&T) -> GroupItemSummary,
    collapsed_tab_groups: &std::collections::HashSet<String>,
) -> Vec<TabGrouped<T>> {
    let mut groups: Vec<(TabGroupInfo, Vec<T>)> = Vec::new();
    let mut index_by_identity: HashMap<(String, String, String), usize> = HashMap::new();
    for (info, item) in items {
        match index_by_identity.get(&info.identity) {
            Some(&index) => groups[index].1.push(item),
            None => {
                index_by_identity.insert(info.identity.clone(), groups.len());
                groups.push((info, vec![item]));
            }
        }
    }
    let mut rows = Vec::new();
    for (info, items) in groups {
        // One pass, no allocation: fold status, background and staleness.
        let mut status: Option<crate::api::schema::AgentStatus> = None;
        let mut background = false;
        let mut stale = !items.is_empty();
        for summary in items.iter().map(&summary_of) {
            status = Some(match status {
                Some(current) => highest_priority_status(current, summary.status),
                None => summary.status,
            });
            background |= summary.background;
            stale &= summary.stale;
        }
        let status = status.unwrap_or(crate::api::schema::AgentStatus::Idle);
        let collapsed = collapsed_tab_groups.contains(&info.collapse_key);
        rows.push(TabGrouped::Header(TabGroupHeader {
            tab_group_key: info.collapse_key,
            label: info.label,
            machine: info.machine,
            workspace: info.workspace,
            agent_count: items.len(),
            status,
            background,
            stale,
            collapsed,
        }));
        if !collapsed {
            rows.extend(items.into_iter().map(TabGrouped::Item));
        }
    }
    rows
}

/// Rows are compact ("name · Kind") whenever the panel groups by tab (the
/// header already carries the space/tab context) or shows only the current
/// space.
pub(super) fn compact_agent_rows(config: &ClientShellConfig) -> bool {
    config.agent_panel_group_by_tab
        || config.agent_panel_sort == crate::config::AgentPanelSortConfig::CurrentSpace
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
    render_grouped_agent_list(
        buffer,
        area,
        &panel_rows,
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

/// Render a tab-grouped agent list through the shared scrolling list path.
/// Header rows register a collapse hit target instead of an agent target.
pub(super) fn render_grouped_agent_list<T>(
    buffer: &mut Buffer,
    area: Rect,
    rows: &[TabGrouped<T>],
    config: &ClientShellConfig,
    agent_scroll: &mut usize,
    hits: &mut ShellHitMap,
    row_lines: impl Fn(&T) -> usize,
    mut render_item: impl FnMut(&mut Buffer, Rect, &T, &mut ShellHitMap),
) {
    render_agent_list(
        buffer,
        area,
        rows,
        None,
        config,
        agent_scroll,
        hits,
        |row| match row {
            TabGrouped::Header(_) => 1,
            TabGrouped::Item(item) => row_lines(item),
        },
        |buffer, rect, row, hits| match row {
            TabGrouped::Header(header) => {
                hits.agent_tab_groups
                    .push((rect, header.tab_group_key.clone()));
                render_tab_group_header(buffer, rect, header, config);
            }
            TabGrouped::Item(item) => render_item(buffer, rect, item, hits),
        },
    );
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
    let palette = &config.palette;
    let collapse_icon = if header.collapsed { "▶" } else { "▼" };
    let label_fg = config
        .workspace_color(header.machine.as_deref(), &header.workspace)
        .unwrap_or(palette.overlay1);
    let spans = vec![
        ratatui::text::Span::styled(
            format!("{collapse_icon} "),
            Style::default().fg(palette.overlay0),
        ),
        ratatui::text::Span::styled(
            format!("{} ", status_icon(header.status, config.status_indicators)),
            Style::default().fg(status_color(header.status, palette)),
        ),
        ratatui::text::Span::styled(
            header.label.clone(),
            Style::default().fg(label_fg).add_modifier(Modifier::BOLD),
        ),
        ratatui::text::Span::styled(
            format!(" ({})", header.agent_count),
            Style::default().fg(palette.overlay0),
        ),
    ];
    // The group marker is reserved before the label so a long (CJK) tab name
    // is clipped first; a collapsed group keeps its only background hint.
    let marker = header
        .background
        .then(|| format!(" {BACKGROUND_TASK_MARKER}"))
        .filter(|marker| (display_width(marker) as u16) < rect.width);
    let marker_width = marker.as_deref().map_or(0, display_width) as u16;
    let label_width = rect.width - marker_width;
    let line = Line::from(spans);
    let content_width = (line.width() as u16).min(label_width);
    // Paragraph lays out by display width, so wide (CJK) characters are kept
    // whole and the label is clipped at the cell boundary, never mid-glyph.
    Paragraph::new(line).render(Rect::new(rect.x, rect.y, label_width, 1), buffer);
    if let Some(marker) = marker {
        put_text(
            buffer,
            rect.x + content_width,
            rect.y,
            marker_width,
            &marker,
            background_marker_style(palette),
        );
    }
    if header.stale {
        buffer.set_style(
            Rect::new(rect.x, rect.y, rect.width, 1),
            Style::default()
                .fg(palette.overlay0)
                .add_modifier(Modifier::DIM),
        );
    }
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
            .map(TabGrouped::Item)
            .collect();
    }
    let items = ordered_agent_pane_ids(snapshot, config.agent_panel_sort)
        .into_iter()
        .filter_map(|pane_id| {
            let agent = snapshot.agents.iter().find(|agent| agent.pane_id == pane_id)?;
            let info = tab_group_info(snapshot, agent, machine, "", config.agent_panel_sort)?;
            let row = agent_row_with_context(snapshot, &pane_id, config, machine, true)?;
            Some((info, row))
        });
    group_rows_by_tab(items, AgentRow::group_summary, collapsed_tab_groups)
}

pub(super) fn highest_priority_status(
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
    agent_row_with_context(snapshot, pane_id, config, machine, compact_agent_rows(config))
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
    
    // Compact rows show the agent's own name (supports CJK), then " · Kind"
    // is appended at render time. Prefer the user-given name over the
    // detected agent so "名字 · Claude" reads naturally.
    let compact_name = agent
        .name
        .as_deref()
        .or(agent.display_agent.as_deref())
        .or(agent.title.as_deref())
        .or(agent.agent.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("unnamed");
    let rows = if omit_context_prefix {
        // Single row: state_icon + agent_name, no machine/workspace/tab
        vec![vec![
            crate::ui::ResolvedToken {
                kind: crate::ui::ResolvedTokenKind::StateIcon,
                style: Default::default(),
            },
            crate::ui::ResolvedToken {
                kind: crate::ui::ResolvedTokenKind::Agent(
                    compact_name.to_string()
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
        agent_kind: omit_context_prefix
            .then(|| compact_agent_kind(agent, compact_name))
            .flatten(),
        status: agent.agent_status,
        focused: agent.focused,
        // Some(0) means "running, count unknown" and renders a bare marker.
        background_tasks: agent.background_tasks,
        rows,
    })
}

/// "Claude" / "Codex" / ... for the compact row suffix. Remote snapshots may
/// only carry the agent in `display_agent`, so fall back to it. Returns None
/// when the kind is unknown or would just repeat the name.
fn compact_agent_kind(
    agent: &crate::protocol::ClientShellAgent,
    name: &str,
) -> Option<String> {
    let kind = [agent.agent.as_deref(), agent.display_agent.as_deref()]
        .into_iter()
        .flatten()
        .find_map(crate::detect::parse_agent_label)?;
    let label = crate::detect::agent_label(kind);
    if label.eq_ignore_ascii_case(name) {
        return None;
    }
    let mut chars = label.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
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
    let marker = row.background_tasks.map(background_task_marker);
    for (index, tokens) in rows.iter().take(rect.height as usize).enumerate() {
        let indent = if index == 0 { 1 } else { 3 };
        let available = rect.width.saturating_sub(indent as u16) as usize;
        // The background marker is reserved first so a long (CJK) name is
        // clipped before the marker ever is.
        let marker_width = match (index, &marker) {
            (0, Some(marker)) if display_width(marker) < available => display_width(marker),
            _ => 0,
        };
        let mut spans = vec![ratatui::text::Span::raw(" ".repeat(indent))];
        let token_spans = crate::ui::resolved_token_spans(
            tokens,
            icon,
            status_style,
            name_style,
            secondary,
            secondary,
            palette,
            available - marker_width,
        );
        // Measure only rows that carry a marker; plain rows keep the old path.
        let used: usize = if marker_width > 0 {
            token_spans
                .iter()
                .map(|span| display_width(span.content.as_ref()))
                .sum()
        } else {
            0
        };
        spans.extend(token_spans);

        // Show agent kind on first row after name
        if index == 0 {
            if let Some(kind) = &row.agent_kind {
                let kind_text = format!(" · {}", kind);
                if marker_width == 0 || used + display_width(&kind_text) + marker_width <= available
                {
                    let kind_fg = workspace_color.unwrap_or(palette.overlay1);
                    spans.push(ratatui::text::Span::styled(
                        kind_text,
                        Style::default().fg(kind_fg),
                    ));
                }
            }
            if marker_width > 0 {
                if let Some(marker) = &marker {
                    spans.push(ratatui::text::Span::styled(
                        marker.clone(),
                        background_marker_style(palette),
                    ));
                }
            }
        }

        Paragraph::new(Line::from(spans)).style(row_style).render(
            Rect::new(rect.x, rect.y + index as u16, rect.width, 1),
            buffer,
        );
    }
}

/// Shown after agents (and on tab group headers) that report background tasks.
pub(super) const BACKGROUND_TASK_MARKER: &str = "⟳";

/// ` ⟳N` for a known count, ` ⟳` when the count is unknown (zero).
pub(super) fn background_task_marker(count: u32) -> String {
    if count == 0 {
        format!(" {BACKGROUND_TASK_MARKER}")
    } else {
        format!(" {BACKGROUND_TASK_MARKER}{count}")
    }
}

/// Calm color: background work is informational, not an alert.
pub(super) fn background_marker_style(palette: &crate::app::state::Palette) -> Style {
    Style::default().fg(palette.blue)
}

fn put_text(buffer: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    // Width-aware: wide (CJK) characters occupy two cells.
    super::render::put_text(buffer, x, y, width, text, style);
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
