//! Agent panel in the multi-machine view, rendered through the real
//! `ClientShellState::compose` entry point (the same path the live client
//! draws with) into a ratatui buffer.
//!
//! These fixtures mirror the reported setup: Local / 13电脑 / 32电脑 / 68电脑,
//! every endpoint supporting agent-view projection (as real servers do), and
//! focus on `68电脑 · infinite-canvas2`.

use super::*;
use crate::client::endpoint::{ClientEndpointStatus, ProfileId, SavedSshEndpoint};
use crossterm::event::{KeyModifiers, MouseButton, MouseEventKind};

const KAIFENG_LIKE_CONFIG: &str = r##"
[ui]
agent_panel_sort = "current_workspace"
agent_panel_group_by_tab = true

[ui.workspace_colors]
"Style Feed Prototype" = "#f5c2e7"
"Gymnastics2024" = "#94e2d5"
"68电脑 · infinite-canvas2" = "#d2a679"
"32电脑 · 3D Gen Studio" = "#74c7ec"
"##;

const COLS: u16 = 120;
const ROWS: u16 = 44;

fn profile(id: &str, label: &str, target: &str) -> SavedSshEndpoint {
    SavedSshEndpoint {
        id: ProfileId::parse(id).unwrap(),
        label: label.into(),
        target: target.into(),
        session: "default".into(),
        enabled: true,
    }
}

fn ws(id: &str, label: &str, focused: bool) -> ClientShellWorkspace {
    ClientShellWorkspace {
        workspace_id: id.into(),
        active_tab_id: format!("{id}_t1"),
        new_workspace_cwd: "/repo".into(),
        number: 1,
        label: label.into(),
        custom_label: true,
        branch: None,
        git_ahead_behind: None,
        tokens: Vec::new(),
        worktree: None,
        focused,
        agent_status: AgentStatus::Idle,
    }
}

fn tab(id: &str, workspace_id: &str, number: usize, label: &str) -> ClientShellTab {
    ClientShellTab {
        tab_id: id.into(),
        workspace_id: workspace_id.into(),
        number,
        label: label.into(),
        custom_label: true,
        zoomed: false,
        focused: false,
        agent_status: AgentStatus::Idle,
    }
}

fn agent(
    pane_id: &str,
    workspace_id: &str,
    tab_id: &str,
    name: &str,
    kind: Option<&str>,
    display_agent: Option<&str>,
    status: AgentStatus,
    seq: u64,
) -> ClientShellAgent {
    ClientShellAgent {
        pane_id: pane_id.into(),
        workspace_id: workspace_id.into(),
        tab_id: tab_id.into(),
        name: Some(name.into()),
        display_agent: display_agent.map(str::to_string),
        agent: kind.map(str::to_string),
        title: None,
        terminal_title: None,
        terminal_title_stripped: None,
        agent_status: status,
        state_change_seq: seq,
        state_labels: Vec::new(),
        tokens: Vec::new(),
        focused: false,
        background_tasks: None,
    }
}

fn pane_for(agent: &ClientShellAgent) -> ClientShellPane {
    ClientShellPane {
        pane_id: agent.pane_id.clone(),
        workspace_id: agent.workspace_id.clone(),
        tab_id: agent.tab_id.clone(),
        label: None,
        cwd: Some("/repo".into()),
        foreground_cwd: Some("/repo".into()),
        focused: false,
        right_click_passthrough: false,
    }
}

fn finish(mut snap: ClientShellSnapshot, boot: &str, focused_ws: &str) -> ClientShellSnapshot {
    snap.boot_id = boot.into();
    snap.focused_workspace_id = Some(focused_ws.into());
    snap.focused_tab_id = snap
        .tabs
        .iter()
        .find(|tab| tab.workspace_id == focused_ws)
        .map(|tab| tab.tab_id.clone());
    snap.panes = snap.agents.iter().map(pane_for).collect();
    snap.focused_pane_id = snap
        .agents
        .iter()
        .find(|agent| agent.workspace_id == focused_ws)
        .map(|agent| agent.pane_id.clone());
    snap
}

/// Local: two spaces whose agents interleave by status, so any adjacency-based
/// grouping would split each tab into several groups.
fn local_snapshot() -> ClientShellSnapshot {
    let mut snap = snapshot();
    snap.workspaces = vec![
        ws("sfp", "Style Feed Prototype", true),
        ws("gym", "Gymnastics2024", false),
    ];
    snap.tabs = vec![
        tab("sfp_t1", "sfp", 1, "设计组"),
        tab("sfp_t2", "sfp", 2, "后端 API 重构"),
        tab("gym_t1", "gym", 1, "1"),
    ];
    snap.agents = vec![
        agent("sfp:p1", "sfp", "sfp_t1", "画布", Some("claude"), None, AgentStatus::Working, 1),
        agent("gym:p1", "gym", "gym_t1", "gym-a", Some("codex"), None, AgentStatus::Blocked, 2),
        agent("sfp:p2", "sfp", "sfp_t2", "api", Some("codex"), None, AgentStatus::Idle, 3),
        agent("sfp:p3", "sfp", "sfp_t1", "样式", Some("claude"), None, AgentStatus::Blocked, 4),
        agent("gym:p2", "gym", "gym_t1", "gym-b", Some("claude"), None, AgentStatus::Working, 5),
    ];
    finish(snap, "boot-local", "sfp")
}

fn remote_68_snapshot() -> ClientShellSnapshot {
    let mut snap = snapshot();
    snap.workspaces = vec![
        ws("ic", "infinite-canvas2", true),
        ws("other", "other-space", false),
    ];
    snap.tabs = vec![
        tab("ic_t1", "ic", 1, "主线开发"),
        tab("ic_t2", "ic", 2, "设计组"),
        tab("other_t1", "other", 1, "1"),
    ];
    snap.agents = vec![
        // Remote agent detected only through display_agent: kind must still show.
        agent("ic:p1", "ic", "ic_t1", "开发一号", None, Some("codex"), AgentStatus::Working, 1),
        agent("ic:p2", "ic", "ic_t2", "设计师", Some("claude"), None, AgentStatus::Idle, 2),
        agent("other:p1", "other", "other_t1", "should-not-show", Some("claude"), None, AgentStatus::Blocked, 3),
        agent("ic:p3", "ic", "ic_t1", "reviewer", Some("codex"), None, AgentStatus::Blocked, 4),
    ];
    finish(snap, "boot-68", "ic")
}

fn remote_simple(boot: &str, wsid: &str, label: &str, agent_name: &str) -> ClientShellSnapshot {
    let mut snap = snapshot();
    snap.workspaces = vec![ws(wsid, label, true)];
    snap.tabs = vec![tab(&format!("{wsid}_t1"), wsid, 1, "1")];
    snap.agents = vec![agent(
        &format!("{wsid}:p1"),
        wsid,
        &format!("{wsid}_t1"),
        agent_name,
        Some("claude"),
        None,
        AgentStatus::Working,
        1,
    )];
    finish(snap, boot, wsid)
}

struct Fixture {
    state: ClientShellState,
    id_68: ClientEndpointId,
}

fn fixture(config_toml: &str) -> Fixture {
    let config: Config = toml::from_str(config_toml).unwrap();
    let mut state = ClientShellState::new(ClientShellConfig::from_config(&config));
    // Roughly the live sidebar width so full labels fit.
    state.sidebar_width = 40;
    let p13 = profile("13000000000000000000000000000000", "13电脑", "ai@192.168.0.13");
    let p32 = profile("32000000000000000000000000000000", "32电脑", "admin@192.168.0.32");
    let p68 = profile("68000000000000000000000000000000", "68电脑", "admin@192.168.0.68");
    let ids = [p13.id.clone(), p32.id.clone(), p68.id.clone()].map(ClientEndpointId::Ssh);
    state.set_endpoint_catalog(&[p13, p32, p68]);
    for id in &ids {
        state.set_endpoint_status(id, ClientEndpointStatus::Online);
    }
    state.set_snapshot(Box::new(local_snapshot()));
    state.set_endpoint_snapshot(
        &ids[0],
        Box::new(remote_simple("boot-13", "w13", "13电脑", "thirteen-agent")),
    );
    state.set_endpoint_snapshot(
        &ids[1],
        Box::new(remote_simple("boot-32", "w32", "3D Gen Studio", "gen-agent")),
    );
    state.set_endpoint_snapshot(&ids[2], Box::new(remote_68_snapshot()));
    // Real servers advertise agent-view projection; with no explicit view set
    // the configured panel sort must still apply.
    for id in std::iter::once(ClientEndpointId::Local).chain(ids.iter().cloned()) {
        state.set_test_endpoint_agent_view(&id, None);
    }
    Fixture {
        state,
        id_68: ids[2].clone(),
    }
}

fn focus_endpoint(state: &mut ClientShellState, id: &ClientEndpointId, boot: &str) {
    assert!(state.activate_endpoint_projection(id));
    let mut surface = surface();
    surface.boot_id = boot.into();
    state.set_pane_surface(surface);
}

/// Text rows of the composed frame, skipping wide-character continuation
/// cells so CJK text reads exactly as it appears on screen.
fn screen_rows(frame: &crate::client::frame_output::ComposedFrame) -> Vec<String> {
    let buffer = frame.to_ratatui_buffer().expect("frame buffer");
    (0..buffer.area.height)
        .map(|y| {
            let mut line = String::new();
            let mut x = 0;
            while x < buffer.area.width {
                let symbol = buffer[(x, y)].symbol();
                line.push_str(symbol);
                x += (unicode_width::UnicodeWidthStr::width(symbol) as u16).max(1);
            }
            line.trim_end().to_string()
        })
        .collect()
}

/// Sidebar part of the agents section (from the " agents" title down).
fn agent_panel(rows: &[String], sidebar_width: u16) -> Vec<String> {
    let start = rows
        .iter()
        .position(|row| row.starts_with(" agents"))
        .expect("agents panel title");
    rows[start..]
        .iter()
        .map(|row| {
            let mut out = String::new();
            let mut width = 0usize;
            for ch in row.chars() {
                let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if width + w > sidebar_width as usize {
                    break;
                }
                out.push(ch);
                width += w;
            }
            out.trim_end_matches(['│', ' ']).to_string()
        })
        .filter(|row| !row.is_empty() && !row.contains('«'))
        .collect()
}

fn render_panel(state: &mut ClientShellState) -> (Vec<String>, Vec<String>) {
    let frame = state.compose(COLS, ROWS).expect("composed frame");
    let rows = screen_rows(&frame);
    // The agent body rect is what the renderer actually used for the panel.
    let panel = agent_panel(&rows, state.hits.agent_body.right());
    (rows, panel)
}

#[test]
fn multi_machine_current_space_shows_only_focused_space_grouped_by_tab() {
    let Fixture { mut state, id_68 } = fixture(KAIFENG_LIKE_CONFIG);
    focus_endpoint(&mut state, &id_68, "boot-68");
    let (rows, panel) = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== full frame ===\n{}\n=== agents panel ===\n{text}\n===", rows.join("\n"));

    // Header shows the configured mode.
    assert!(panel[0].ends_with("current"), "mode label: {:?}", panel[0]);
    // Only 68电脑 · infinite-canvas2 agents.
    for hidden in ["画布", "样式", "api", "gym-a", "gym-b", "thirteen-agent", "gen-agent", "should-not-show"] {
        assert!(!text.contains(hidden), "{hidden} leaked into panel:\n{text}");
    }
    // One group per tab, header is the full tab name (CJK intact).
    assert_eq!(text.matches("主线开发").count(), 1, "{text}");
    assert_eq!(text.matches("设计组").count(), 1, "{text}");
    assert!(panel.iter().any(|row| row.starts_with("▼") && row.contains("主线开发 (2)")), "{text}");
    assert!(panel.iter().any(|row| row.starts_with("▼") && row.contains("设计组 (1)")), "{text}");
    // Compact rows: "name · Kind", no machine/space prefix.
    assert!(text.contains("开发一号 · Codex"), "remote kind via display_agent:\n{text}");
    assert!(text.contains("reviewer · Codex"), "{text}");
    assert!(text.contains("设计师 · Claude"), "{text}");
    for row in panel.iter().filter(|row| !row.starts_with('▼') && !row.starts_with('▶')).skip(1) {
        assert!(!row.contains("Local"), "row has machine prefix: {row}");
        assert!(!row.contains("68电脑"), "row has machine prefix: {row}");
        assert!(!row.contains("infinite-canvas2"), "row has space prefix: {row}");
    }
    // Agents of a tab sit directly under that tab's header.
    let main = panel.iter().position(|row| row.contains("主线开发")).unwrap();
    let design = panel.iter().position(|row| row.contains("设计组 (")).unwrap();
    let dev = panel.iter().position(|row| row.contains("开发一号")).unwrap();
    let reviewer = panel.iter().position(|row| row.contains("reviewer")).unwrap();
    let designer = panel.iter().position(|row| row.contains("设计师")).unwrap();
    let (first, second) = if main < design { (main, design) } else { (design, main) };
    let in_group = |row: usize, header: usize| {
        row > header && (header == first && row < second || header == second && row > second)
    };
    assert!(in_group(dev, main) && in_group(reviewer, main), "{text}");
    assert!(in_group(designer, design), "{text}");
}

#[test]
fn multi_machine_current_space_follows_focus_to_local_space() {
    let Fixture { mut state, .. } = fixture(KAIFENG_LIKE_CONFIG);
    focus_endpoint(&mut state, &ClientEndpointId::Local, "boot-local");
    let (_, panel) = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== agents panel (Local · Style Feed Prototype) ===\n{text}\n===");
    assert!(text.contains("画布 · Claude") && text.contains("样式 · Claude"), "{text}");
    assert!(text.contains("api · Codex"), "{text}");
    for hidden in ["gym-a", "gym-b", "开发一号", "reviewer", "thirteen-agent"] {
        assert!(!text.contains(hidden), "{hidden} leaked:\n{text}");
    }
    // Interleaved agents of the same tab still form exactly one group.
    assert_eq!(text.matches("设计组").count(), 1, "{text}");
    assert_eq!(text.matches("后端 API 重构").count(), 1, "{text}");
    assert!(text.contains("设计组 (2)"), "{text}");
}

#[test]
fn priority_mode_never_splits_a_tab_into_several_groups() {
    let config = KAIFENG_LIKE_CONFIG.replace("current_workspace", "priority");
    let Fixture { mut state, id_68 } = fixture(&config);
    focus_endpoint(&mut state, &id_68, "boot-68");
    let (_, panel) = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== agents panel (priority) ===\n{text}\n===");
    assert!(panel[0].ends_with("priority"));
    let headers = panel
        .iter()
        .filter(|row| row.starts_with('▼') || row.starts_with('▶'))
        .cloned()
        .collect::<Vec<_>>();
    let mut unique = headers.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(headers.len(), unique.len(), "duplicate groups:\n{text}");
    // Outside CurrentSpace the header carries the space so groups stay readable.
    assert_eq!(text.matches("Style Feed Prototype · 设计组").count(), 1, "{text}");
    let header = panel
        .iter()
        .position(|row| row.contains("Style Feed Prototype · 设计组"))
        .unwrap();
    assert!(panel[header + 1].contains("样式") && panel[header + 2].contains("画布"), "{text}");
}

#[test]
fn configured_sort_wins_over_stale_header_toggle_preference_at_startup() {
    let dir = std::env::temp_dir().join(format!("herdr-pref-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("local.json");
    std::fs::write(&path, r#"{"agent_panel_sort":"priority"}"#).unwrap();
    let config: Config = toml::from_str(KAIFENG_LIKE_CONFIG).unwrap();
    let state =
        ClientShellState::new(ClientShellConfig::from_config(&config).with_preferences_path(path));
    assert_eq!(
        state.config.agent_panel_sort,
        crate::config::AgentPanelSortConfig::CurrentSpace
    );
    assert!(!state.agent_panel_sort_manual, "stale preference must be dropped");
    let _ = std::fs::remove_dir_all(&dir);

    for alias in ["current_space", "current_workspace"] {
        let config: Config =
            toml::from_str(&format!("[ui]\nagent_panel_sort = \"{alias}\"\n")).unwrap();
        assert_eq!(
            config.ui.agent_panel_sort,
            crate::config::AgentPanelSortConfig::CurrentSpace
        );
    }
}

#[test]
fn clicking_tab_group_header_collapses_and_expands_it() {
    let Fixture { mut state, id_68 } = fixture(KAIFENG_LIKE_CONFIG);
    focus_endpoint(&mut state, &id_68, "boot-68");
    state.compose(COLS, ROWS).unwrap();
    let (rect, key) = state
        .hits
        .agent_tab_groups
        .iter()
        .find(|(_, key)| key.ends_with("主线开发"))
        .cloned()
        .expect("header hit target");
    assert_eq!(key, "68电脑 · infinite-canvas2 · 主线开发");
    let click = |state: &mut ClientShellState| {
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            state.handle_raw_events(vec![RawInputEvent::Mouse(crossterm::event::MouseEvent {
                kind,
                column: rect.x + 2,
                row: rect.y,
                modifiers: KeyModifiers::empty(),
            })]);
        }
    };
    click(&mut state);
    assert!(state.collapsed_tab_groups.contains(&key));
    let (_, panel) = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== agents panel (主线开发 collapsed) ===\n{text}\n===");
    assert!(panel.iter().any(|row| row.starts_with('▶') && row.contains("主线开发 (2)")), "{text}");
    assert!(!text.contains("开发一号") && !text.contains("reviewer"), "{text}");
    assert!(text.contains("设计师 · Claude"), "{text}");

    click(&mut state);
    assert!(!state.collapsed_tab_groups.contains(&key));
    let (_, panel) = render_panel(&mut state);
    assert!(panel.join("\n").contains("开发一号 · Codex"));
}

#[test]
fn workspace_color_applies_to_header_and_rows() {
    let Fixture { mut state, id_68 } = fixture(KAIFENG_LIKE_CONFIG);
    focus_endpoint(&mut state, &id_68, "boot-68");
    let frame = state.compose(COLS, ROWS).unwrap();
    let buffer = frame.to_ratatui_buffer().unwrap();
    let expected = crate::config::parse_color("#d2a679");
    let body = state.hits.agent_body;
    let find = |needle: char| {
        for y in body.y..body.bottom() {
            for x in body.x..body.right() {
                if buffer[(x, y)].symbol().starts_with(needle) {
                    return Some((x, y));
                }
            }
        }
        None
    };
    for needle in ['主', '开', '设'] {
        let (x, y) = find(needle).unwrap_or_else(|| panic!("{needle} not drawn"));
        assert_eq!(buffer[(x, y)].fg, expected, "{needle} at ({x},{y})");
    }
}
