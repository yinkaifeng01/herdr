//! Background-task marker in the agent panel, rendered through the real
//! `ClientShellState::compose` entry point.
//!
//! An agent may be idle (ready for work) while its own shells/terminals keep
//! running. The status dot keeps its meaning; rows append `⟳N` and tab group
//! headers append `⟳` when any agent in the group has background work.

use super::*;
use crate::client::endpoint::{ClientEndpointStatus, ProfileId, SavedSshEndpoint};

const GROUPED_CURRENT_SPACE: &str = r##"
[ui]
agent_panel_sort = "current_workspace"
agent_panel_group_by_tab = true
"##;

const COLS: u16 = 120;
const ROWS: u16 = 40;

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
    kind: &str,
    status: AgentStatus,
    background_tasks: Option<u32>,
) -> ClientShellAgent {
    ClientShellAgent {
        pane_id: pane_id.into(),
        workspace_id: workspace_id.into(),
        tab_id: tab_id.into(),
        name: Some(name.into()),
        display_agent: None,
        agent: Some(kind.into()),
        title: None,
        terminal_title: None,
        terminal_title_stripped: None,
        agent_status: status,
        state_change_seq: 1,
        state_labels: Vec::new(),
        tokens: Vec::new(),
        focused: false,
        background_tasks,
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
    snap.agent_order = snap.agents.iter().map(|a| a.pane_id.clone()).collect();
    snap
}

/// Local space with two tabs: 美术部 has an idle Codex with one background
/// terminal; 后端 has nothing running in the background.
fn local_snapshot(with_background: bool) -> ClientShellSnapshot {
    let mut snap = snapshot();
    snap.workspaces = vec![ws("sfp", "Style Feed Prototype", true)];
    snap.tabs = vec![
        tab("sfp_t1", "sfp", 1, "美术部"),
        tab("sfp_t2", "sfp", 2, "后端"),
    ];
    let bg = |count: u32| with_background.then_some(count);
    snap.agents = vec![
        agent(
            "sfp:p1",
            "sfp",
            "sfp_t1",
            "art2",
            "codex",
            AgentStatus::Idle,
            bg(1),
        ),
        agent(
            "sfp:p2",
            "sfp",
            "sfp_t1",
            "art3",
            "codex",
            AgentStatus::Idle,
            None,
        ),
        agent(
            "sfp:p3",
            "sfp",
            "sfp_t1",
            "美术总监",
            "claude",
            AgentStatus::Idle,
            bg(2),
        ),
        agent(
            "sfp:p4",
            "sfp",
            "sfp_t2",
            "api",
            "claude",
            AgentStatus::Idle,
            None,
        ),
    ];
    finish(snap, "boot-local", "sfp")
}

fn remote_snapshot() -> ClientShellSnapshot {
    let mut snap = snapshot();
    snap.workspaces = vec![ws("ic", "infinite-canvas2", true)];
    snap.tabs = vec![tab("ic_t1", "ic", 1, "主线开发")];
    snap.agents = vec![
        agent(
            "ic:p1",
            "ic",
            "ic_t1",
            "开发一号",
            "claude",
            AgentStatus::Idle,
            Some(2),
        ),
        agent(
            "ic:p2",
            "ic",
            "ic_t1",
            "reviewer",
            "codex",
            AgentStatus::Working,
            None,
        ),
    ];
    finish(snap, "boot-68", "ic")
}

fn single_machine_state(with_background: bool) -> ClientShellState {
    let config: Config = toml::from_str(GROUPED_CURRENT_SPACE).unwrap();
    let mut state = ClientShellState::new(ClientShellConfig::from_config(&config));
    state.sidebar_width = 40;
    deliver(
        &mut state,
        &ClientEndpointId::Local,
        local_snapshot(with_background),
    );
    state
}

/// Deliver a snapshot the way a server does: the snapshot, then (for the
/// active endpoint) a pane surface carrying the snapshot's boot id and
/// projection revision. `compose()` only presents a matching pair.
fn deliver(state: &mut ClientShellState, endpoint: &ClientEndpointId, snap: ClientShellSnapshot) {
    let (boot, revision) = (snap.boot_id.clone(), snap.revision);
    state.set_endpoint_snapshot(endpoint, Box::new(snap));
    if state.endpoint_is_active(endpoint) {
        let mut surface = surface();
        surface.boot_id = boot;
        surface.projection_revision = revision;
        state.set_pane_surface(surface);
    }
}

/// The same snapshot content as a newer revision, as a server would send it.
fn revised(mut snap: ClientShellSnapshot, revision: u64) -> ClientShellSnapshot {
    snap.revision = revision;
    snap
}

fn multi_machine_state() -> (ClientShellState, ClientEndpointId) {
    let config: Config = toml::from_str(GROUPED_CURRENT_SPACE).unwrap();
    let mut state = ClientShellState::new(ClientShellConfig::from_config(&config));
    state.sidebar_width = 40;
    let profile = SavedSshEndpoint {
        id: ProfileId::parse("68000000000000000000000000000000").unwrap(),
        label: "68电脑".into(),
        target: "admin@192.168.0.68".into(),
        session: "default".into(),
        enabled: true,
    };
    let remote_id = ClientEndpointId::Ssh(profile.id.clone());
    state.set_endpoint_catalog(&[profile]);
    state.set_endpoint_status(&remote_id, ClientEndpointStatus::Online);
    deliver(&mut state, &ClientEndpointId::Local, local_snapshot(true));
    deliver(&mut state, &remote_id, remote_snapshot());
    (state, remote_id)
}

/// Switch the active endpoint and present a surface paired with its snapshot.
fn focus_endpoint(state: &mut ClientShellState, id: &ClientEndpointId, boot: &str) {
    assert!(state.activate_endpoint_projection(id));
    let revision = state
        .endpoints
        .iter()
        .find(|endpoint| &endpoint.endpoint_id == id)
        .and_then(|endpoint| endpoint.snapshot.as_deref())
        .map(|snapshot| {
            assert_eq!(
                snapshot.boot_id, boot,
                "surface must pair with the snapshot"
            );
            snapshot.revision
        })
        .expect("endpoint snapshot");
    let mut surface = surface();
    surface.boot_id = boot.into();
    surface.projection_revision = revision;
    state.set_pane_surface(surface);
}

/// Text rows of the composed frame, skipping wide-character continuation cells.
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

fn render_panel(state: &mut ClientShellState) -> Vec<String> {
    let frame = state.compose(COLS, ROWS).expect("composed frame");
    let rows = screen_rows(&frame);
    // Guard against the "shell unavailable" placeholder, which also draws the
    // sidebar from the snapshot: only a presented snapshot/surface pair shows
    // the pane surface content.
    assert!(state.has_presented_surface(), "no presented pane surface");
    assert!(
        rows.iter().any(|row| row.contains("LIVE")),
        "frame is not the presented snapshot/surface pair:
{}",
        rows.join(
            "
"
        )
    );
    let width = state.hits.agent_body.right() as usize;
    let start = rows
        .iter()
        .position(|row| row.starts_with(" agents"))
        .expect("agents panel title");
    rows[start..]
        .iter()
        .map(|row| {
            let mut out = String::new();
            let mut used = 0usize;
            for ch in row.chars() {
                let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                if used + w > width {
                    break;
                }
                out.push(ch);
                used += w;
            }
            out.trim_end_matches(['│', ' ']).to_string()
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn row_with<'a>(panel: &'a [String], needle: &str) -> &'a str {
    panel
        .iter()
        .find(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no row with {needle:?}:\n{}", panel.join("\n")))
}

#[test]
fn single_machine_row_appends_background_count_and_keeps_idle_dot() {
    let mut state = single_machine_state(true);
    let panel = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== single machine ===\n{text}\n===");

    let art2 = row_with(&panel, "art2");
    assert!(art2.ends_with("art2 · Codex ⟳1"), "{art2:?}\n{text}");
    // CJK name: marker follows the kind with the count intact.
    let director = row_with(&panel, "美术总监");
    assert!(
        director.ends_with("美术总监 · Claude ⟳2"),
        "{director:?}\n{text}"
    );
    // Agents without background work get no marker.
    assert!(!row_with(&panel, "art3").contains('⟳'), "{text}");
    assert!(!row_with(&panel, "api ·").contains('⟳'), "{text}");
    // State dot is unchanged: idle agents keep the idle icon.
    let idle_icon = status_icon(AgentStatus::Idle, state.config.status_indicators);
    assert!(
        art2.contains(idle_icon),
        "{art2:?} should keep {idle_icon:?}"
    );
}

#[test]
fn single_machine_group_header_summarises_background_tasks() {
    let mut state = single_machine_state(true);
    let panel = render_panel(&mut state);
    let text = panel.join("\n");

    let art_header = row_with(&panel, "美术部 (");
    assert!(art_header.starts_with('▼'), "{art_header:?}");
    assert!(
        art_header.ends_with("美术部 (3) ⟳"),
        "{art_header:?}\n{text}"
    );
    let backend_header = row_with(&panel, "后端 (");
    assert!(
        backend_header.ends_with("后端 (1)"),
        "{backend_header:?}\n{text}"
    );
}

#[test]
fn no_background_field_shows_no_marker() {
    let mut state = single_machine_state(false);
    let panel = render_panel(&mut state);
    let text = panel.join("\n");
    assert!(!text.contains('⟳'), "{text}");
    assert!(row_with(&panel, "art2").ends_with("art2 · Codex"), "{text}");
}

#[test]
fn old_endpoint_snapshot_without_field_deserializes_without_marker() {
    // A 0.9.5 endpoint omits `background_tasks` entirely.
    let mut value = serde_json::to_value(agent(
        "w:p1",
        "w",
        "w_t1",
        "legacy",
        "claude",
        AgentStatus::Idle,
        Some(3),
    ))
    .unwrap();
    value.as_object_mut().unwrap().remove("background_tasks");
    let legacy: ClientShellAgent = serde_json::from_value(value).unwrap();
    assert_eq!(legacy.background_tasks, None);
}

#[test]
fn multi_machine_remote_rows_and_header_show_marker() {
    let (mut state, remote_id) = multi_machine_state();
    for id in [ClientEndpointId::Local, remote_id.clone()] {
        state.set_test_endpoint_agent_view(&id, None);
    }
    focus_endpoint(&mut state, &remote_id, "boot-68");
    let panel = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== multi machine (remote focus) ===\n{text}\n===");

    assert!(
        row_with(&panel, "开发一号").ends_with("开发一号 · Claude ⟳2"),
        "{text}"
    );
    assert!(!row_with(&panel, "reviewer").contains('⟳'), "{text}");
    assert!(
        row_with(&panel, "主线开发 (").ends_with("主线开发 (2) ⟳"),
        "{text}"
    );
    // Local agents are filtered out by current-space mode.
    assert!(!text.contains("art2"), "{text}");
}

#[test]
fn multi_machine_local_focus_shows_local_markers() {
    let (mut state, remote_id) = multi_machine_state();
    for id in [ClientEndpointId::Local, remote_id] {
        state.set_test_endpoint_agent_view(&id, None);
    }
    focus_endpoint(&mut state, &ClientEndpointId::Local, "boot-local");
    let panel = render_panel(&mut state);
    let text = panel.join("\n");
    assert!(
        row_with(&panel, "art2").ends_with("art2 · Codex ⟳1"),
        "{text}"
    );
    assert!(
        row_with(&panel, "美术部 (").ends_with("美术部 (3) ⟳"),
        "{text}"
    );
}

#[test]
fn multi_machine_agent_view_projection_rows_show_marker() {
    use crate::api::schema::{
        AgentViewBuiltinField, AgentViewField, AgentViewFilter, AgentViewValue,
    };

    let (mut state, remote_id) = multi_machine_state();
    // Real endpoints label the snapshot when a view is active.
    let mut local = local_snapshot(true);
    local.agent_view_label = Some("idle".into());
    deliver(&mut state, &ClientEndpointId::Local, revised(local, 2));
    let mut remote = remote_snapshot();
    remote.agent_view_label = Some("idle".into());
    deliver(&mut state, &remote_id, revised(remote, 2));
    let view = crate::api::schema::AgentViewSetParams {
        source: "example.views".into(),
        label: Some("idle".into()),
        filter: Some(AgentViewFilter::Eq {
            field: AgentViewField::Builtin(AgentViewBuiltinField::Status),
            value: AgentViewValue::String("idle".into()),
        }),
        sort: Vec::new(),
    };
    for id in [ClientEndpointId::Local, remote_id.clone()] {
        state.set_test_endpoint_agent_view(&id, Some(view.clone()));
    }
    focus_endpoint(&mut state, &remote_id, "boot-68");
    let panel = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== agent view projection ===\n{text}\n===");

    assert!(
        panel[0].ends_with("idle"),
        "projection label: {:?}\n{text}",
        panel[0]
    );
    let remote = row_with(&panel, "开发一号");
    assert!(remote.contains("⟳2"), "{remote:?}\n{text}");
    let local = row_with(&panel, "art2");
    assert!(local.contains("⟳1"), "{local:?}\n{text}");
    assert!(!row_with(&panel, "art3").contains('⟳'), "{text}");
    // The projection filters by status: the working reviewer is hidden.
    assert!(!text.contains("reviewer"), "{text}");
}

#[test]
fn narrow_panel_clips_long_cjk_name_before_marker() {
    let mut state = single_machine_state(true);
    let mut snap = local_snapshot(true);
    snap.agents[2].name = Some("美术总监负责全部角色与场景的风格把控".into());
    deliver(&mut state, &ClientEndpointId::Local, revised(snap, 2));
    state.sidebar_width = 24;
    let panel = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== narrow ===\n{text}\n===");

    let row = row_with(&panel, "美术总监");
    assert!(
        row.ends_with("⟳2"),
        "marker must survive clipping: {row:?}\n{text}"
    );
    // No half-rendered wide glyph: every char in the row is whole.
    assert!(!row.contains('\u{FFFD}'), "{row:?}");
}

/// Foreground of the first `⟳` cell on the frame row containing `needle`.
fn marker_style(state: &mut ClientShellState, needle: &str) -> ratatui::style::Style {
    let frame = state.compose(COLS, ROWS).expect("composed frame");
    assert!(state.has_presented_surface(), "no presented pane surface");
    let buffer = frame.to_ratatui_buffer().expect("frame buffer");
    let rows = screen_rows(&frame);
    assert!(
        rows.iter().any(|row| row.contains("LIVE")),
        "placeholder frame"
    );
    let y = rows
        .iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no row with {needle:?}:\n{}", rows.join("\n")));
    let x = (0..buffer.area.width)
        .find(|&x| buffer[(x, y as u16)].symbol() == "⟳")
        .unwrap_or_else(|| panic!("no marker on row {:?}", rows[y]));
    buffer[(x, y as u16)].style()
}

#[test]
fn narrow_collapsed_group_header_keeps_marker_for_long_cjk_tab_name() {
    let mut state = single_machine_state(true);
    let mut snap = local_snapshot(true);
    snap.tabs[0].label = "美术部负责全部角色与场景风格把控".into();
    deliver(&mut state, &ClientEndpointId::Local, revised(snap, 2));
    state
        .collapsed_tab_groups
        .insert("Style Feed Prototype · 美术部负责全部角色与场景风格把控".into());
    state.sidebar_width = 22;
    let panel = render_panel(&mut state);
    let text = panel.join("\n");
    eprintln!("=== narrow collapsed ===\n{text}\n===");

    let header = row_with(&panel, "美术部");
    assert!(
        header.starts_with('▶'),
        "collapsed header: {header:?}\n{text}"
    );
    assert!(
        header.ends_with('⟳'),
        "marker must survive clipping: {header:?}\n{text}"
    );
    // Collapsed: the agent rows are hidden, the header is the only hint.
    assert!(!text.contains("art2"), "{text}");
    assert!(!row_with(&panel, "后端").contains('⟳'), "{text}");
}

#[test]
fn marker_uses_calm_color_and_dims_with_offline_endpoint() {
    let (mut state, remote_id) = multi_machine_state();
    for id in [ClientEndpointId::Local, remote_id.clone()] {
        state.set_test_endpoint_agent_view(&id, None);
    }
    focus_endpoint(&mut state, &remote_id, "boot-68");
    let blue = state.config.palette.blue;
    let online_header = marker_style(&mut state, "主线开发 (");
    let online_row = marker_style(&mut state, "开发一号");
    assert_eq!(online_header.fg, Some(blue));
    assert_eq!(online_row.fg, Some(blue));
    assert!(!online_header.add_modifier.contains(Modifier::DIM));

    state.set_endpoint_status(&remote_id, ClientEndpointStatus::Reconnecting);
    let overlay0 = state.config.palette.overlay0;
    let offline_header = marker_style(&mut state, "主线开发 (");
    let offline_row = marker_style(&mut state, "开发一号");
    for style in [offline_header, offline_row] {
        assert_eq!(
            style.fg,
            Some(overlay0),
            "offline marker must dim like its row"
        );
        assert!(style.add_modifier.contains(Modifier::DIM));
    }
}

#[test]
fn later_snapshot_without_background_removes_markers() {
    let mut state = single_machine_state(true);
    let before = render_panel(&mut state);
    let text = before.join(
        "
",
    );
    assert!(
        row_with(&before, "art2").ends_with("art2 · Codex ⟳1"),
        "{text}"
    );
    assert!(
        row_with(&before, "美术部 (").ends_with("美术部 (3) ⟳"),
        "{text}"
    );

    // The next revision reports no background work: snapshot plus its surface.
    deliver(
        &mut state,
        &ClientEndpointId::Local,
        revised(local_snapshot(false), 2),
    );
    let after = render_panel(&mut state);
    let text = after.join(
        "
",
    );
    assert!(!text.contains('⟳'), "{text}");
    assert!(row_with(&after, "art2").ends_with("art2 · Codex"), "{text}");
    assert!(
        row_with(&after, "美术部 (").ends_with("美术部 (3)"),
        "{text}"
    );
}
