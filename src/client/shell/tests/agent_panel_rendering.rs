use super::*;
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use crate::client::endpoint::ProfileId;

/// Real rendering test: local + remote SSH endpoints, focused on remote workspace,
/// with current_space filter, tab grouping, and agent kind display
#[test]
fn agent_panel_renders_filtered_grouped_with_kind_labels() {
    let mut base_config = crate::config::Config::default();
    base_config.ui.agent_panel_sort = crate::config::AgentPanelSortConfig::CurrentSpace;
    base_config.ui.agent_panel_group_by_tab = true;
    base_config.ui.workspace_colors.insert("Style Feed Prototype".to_string(), "blue".to_string());
    base_config.ui.workspace_colors.insert("68电脑 · infinite-canvas2".to_string(), "green".to_string());
    
    let config = ClientShellConfig::from_config(&base_config);
    
    // Create local endpoint snapshot with agents in "Style Feed Prototype" workspace
    let mut local_snapshot = snapshot();
    local_snapshot.focused_workspace_id = Some("ws_remote".into()); // Focused on REMOTE workspace
    local_snapshot.workspaces = vec![
        ClientShellWorkspace {
            workspace_id: "ws_local".into(),
            active_tab_id: "tab_local_1".into(),
            new_workspace_cwd: "/local".into(),
            number: 1,
            label: "Style Feed Prototype".into(),
            custom_label: false,
            branch: Some("main".into()),
            git_ahead_behind: None,
            tokens: Vec::new(),
            worktree: None,
            focused: false, // NOT focused
            agent_status: AgentStatus::Working,
        },
    ];
    local_snapshot.tabs = vec![
        ClientShellTab {
            tab_id: "tab_local_1".into(),
            workspace_id: "ws_local".into(),
            number: 1,
            label: "frontend".into(),
            custom_label: true,
            zoomed: false,
            focused: false,
            agent_status: AgentStatus::Working,
        },
    ];
    local_snapshot.agents = vec![
        ClientShellAgent {
            pane_id: "pane_local_1".into(),
            workspace_id: "ws_local".into(),
            tab_id: "tab_local_1".into(),
            name: Some("glow-ui".into()),
            agent: Some("claude".into()), // Will show " · Claude"
            display_agent: None,
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: AgentStatus::Working,
            state_change_seq: 1,
            state_labels: vec![],
            tokens: vec![],
            focused: false,
            background_tasks: None,
        },
        ClientShellAgent {
            pane_id: "pane_local_2".into(),
            workspace_id: "ws_local".into(),
            tab_id: "tab_local_1".into(),
            name: Some("style-feed".into()),
            agent: Some("claude".into()),
            display_agent: None,
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: AgentStatus::Idle,
            state_change_seq: 2,
            state_labels: vec![],
            tokens: vec![],
            focused: false,
            background_tasks: None,
        },
    ];
    
    // Create remote endpoint (68电脑) with agents in "infinite-canvas2" workspace
    let mut remote_snapshot = snapshot();
    remote_snapshot.focused_workspace_id = Some("ws_remote".into());
    remote_snapshot.agent_view_label = None; // Ensure no agent view to enable tab grouping
    remote_snapshot.workspaces = vec![
        ClientShellWorkspace {
            workspace_id: "ws_remote".into(),
            active_tab_id: "tab_remote_1".into(),
            new_workspace_cwd: "/remote".into(),
            number: 1,
            label: "infinite-canvas2".into(),
            custom_label: false,
            branch: Some("dev".into()),
            git_ahead_behind: None,
            tokens: Vec::new(),
            worktree: None,
            focused: true, // This is the FOCUSED workspace
            agent_status: AgentStatus::Working,
        },
    ];
    remote_snapshot.tabs = vec![
        ClientShellTab {
            tab_id: "tab_remote_1".into(),
            workspace_id: "ws_remote".into(),
            number: 1,
            label: "1".into(),
            custom_label: false,
            zoomed: false,
            focused: true,
            agent_status: AgentStatus::Working,
        },
        ClientShellTab {
            tab_id: "tab_remote_2".into(),
            workspace_id: "ws_remote".into(),
            number: 2,
            label: "设计组".into(),
            custom_label: true,
            zoomed: false,
            focused: false,
            agent_status: AgentStatus::Idle,
        },
    ];
    remote_snapshot.agents = vec![
        ClientShellAgent {
            pane_id: "pane_remote_1".into(),
            workspace_id: "ws_remote".into(),
            tab_id: "tab_remote_1".into(),
            name: Some("dev1".into()),
            agent: Some("codex".into()), // Will show " · Codex"
            display_agent: None,
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: AgentStatus::Working,
            state_change_seq: 1,
            state_labels: vec![],
            tokens: vec![],
            focused: true,
            background_tasks: None,
        },
        ClientShellAgent {
            pane_id: "pane_remote_2".into(),
            workspace_id: "ws_remote".into(),
            tab_id: "tab_remote_2".into(),
            name: Some("design-g1".into()),
            agent: Some("claude".into()),
            display_agent: None,
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            agent_status: AgentStatus::Idle,
            state_change_seq: 2,
            state_labels: vec![],
            tokens: vec![],
            focused: false,
            background_tasks: None,
        },
    ];
    
    // Build multi-endpoint state
    let mut state = ClientShellState::new(config);
    // Use valid 32-char hex ID for remote endpoint
    let remote_profile_id = ProfileId::parse("68000000000000000000000000000000").unwrap();
    state.active_endpoint_id = ClientEndpointId::Ssh(remote_profile_id.clone());
    
    // Create endpoints using test-only constructor
    state.endpoints.push(ClientShellEndpoint::test_new(
        ClientEndpointId::Local,
        "Local".into(),
        Some(Box::new(local_snapshot)),
    ));
    
    // Clone remote_snapshot for endpoint and keep one for rendering
    let remote_snapshot_for_active = remote_snapshot.clone();
    state.endpoints.push(ClientShellEndpoint::test_new(
        ClientEndpointId::Ssh(remote_profile_id),
        "68电脑".into(),
        Some(Box::new(remote_snapshot)),
    ));
    
    // Render agent panel to test backend
    let backend = TestBackend::new(80, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    
    terminal.draw(|frame| {
        let area = frame.area();
        let buffer = frame.buffer_mut();
        
        // Use the ACTUAL multi-machine tree view render path
        // This is what the user sees: endpoint_sidebar::render_expanded calls endpoint_agents::render_expanded
        let machine_diag = super::machine_diagnostics::MachineDiagnostics::default();
        let mut workspace_scroll = 0;
        let mut agent_scroll = state.agent_scroll;
        let mut tab_scroll = 0;
        let mut reveal_nav_ws = false;
        let mut reveal_focused_ws = false;
        let mut reveal_focused_tab = false;
        let mut render_state = super::render::ShellRenderState {
            machine_diagnostics: &machine_diag,
            endpoints: &state.endpoints,
            active_endpoint_id: &state.active_endpoint_id,
            collapsed_endpoints: &Default::default(),
            collapsed_groups: &Default::default(),
            remote_collapsed_groups: &Default::default(),
            collapsed_tab_groups: &Default::default(),
            workspace_scroll: &mut workspace_scroll,
            agent_scroll: &mut agent_scroll,
            tab_scroll: &mut tab_scroll,
            reveal_focused_workspace: &mut reveal_focused_ws,
            reveal_focused_tab: &mut reveal_focused_tab,
            sidebar_collapsed: false,
            sidebar_section_split: 0.5,
            tab_drag_insert_index: None,
            selected_workspace_id: None,
            reveal_navigation_workspace: &mut reveal_nav_ws,
            dragged_workspace_id: None,
            workspace_drop_indicator_row: None,
        };
        let mut hits = ShellHitMap::default();
        
        // Render full expanded sidebar (machines tree + agents panel)
        super::endpoint_sidebar::render_expanded(
            buffer,
            area,
            Some(&remote_snapshot_for_active),
            &state.config,
            &mut render_state,
            &mut hits,
        );
    }).unwrap();
    
    // Get rendered text
    let buffer = terminal.backend().buffer().clone();
    let rendered_text: Vec<String> = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer.cell((x, y)).unwrap().symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect();
    
    let full_output = rendered_text.join("\n");
    
    // Extract agents panel section (right side, after the divider "│")
    let agents_panel: Vec<&String> = rendered_text.iter()
        .skip_while(|line| !line.contains(" agents"))
        .take_while(|line| !line.contains("«")) // Until collapse toggle
        .collect();
    let agents_panel_text = agents_panel.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n");
    
    eprintln!("\n=== AGENTS PANEL ONLY ===\n{}\n=== END ===", agents_panel_text);
    
    // Verify: agents panel should ONLY show agents from focused workspace "infinite-canvas2" (ws_remote)
    // Should NOT show local workspace agents in the agents panel
    assert!(!agents_panel_text.contains("glow-ui"), 
        "Agents panel should NOT show agents from unfocused local workspace\nPanel:\n{}", agents_panel_text);
    assert!(!agents_panel_text.contains("style-feed"), 
        "Agents panel should NOT show agents from unfocused local workspace\nPanel:\n{}", agents_panel_text);
    
    // Should show remote workspace agents in agents panel
    assert!(agents_panel_text.contains("dev1"), 
        "Agents panel should show agent from focused workspace\nPanel:\n{}", agents_panel_text);
    assert!(agents_panel_text.contains("design-g1"), 
        "Agents panel should show agent from focused workspace\nPanel:\n{}", agents_panel_text);
    
    // Should show tab group headers with collapse icons
    assert!(agents_panel_text.contains("▼") || agents_panel_text.contains("▶"), 
        "Should show tab group header with collapse icon\nPanel:\n{}", agents_panel_text);
    
    // Should show Chinese tab label in header (TestBackend CJK rendering may show only first char with spacing)
    // Real output will display full "设计组" - this is a TestBackend rendering artifact
    assert!(agents_panel_text.contains("设"), 
        "Should show Chinese tab label (at least first character) in header\nPanel:\n{}", agents_panel_text);
    
    // Should show agent kind labels "Codex" and "Claude"
    assert!(agents_panel_text.contains("Codex"), 
        "Should show agent kind Codex\nPanel:\n{}", agents_panel_text);
    assert!(agents_panel_text.contains("Claude"), 
        "Should show agent kind Claude\nPanel:\n{}", agents_panel_text);
    
    // Should show simplified rows: just agent name + kind, no redundant prefixes
    assert!(agents_panel_text.contains("dev1"), 
        "Should show agent name dev1\nPanel:\n{}", agents_panel_text);
    assert!(agents_panel_text.contains("design-g1"), 
        "Should show agent name design-g1\nPanel:\n{}", agents_panel_text);
    
    // Should NOT show redundant machine/workspace in agent rows (they're in the header now)
    for line in &agents_panel {
        if line.trim_start().starts_with("●") || line.trim_start().starts_with("○") {
            assert!(!line.contains("infinite-canvas2"), 
                "Agent row should not contain workspace name (it's in header)\nRow: {}", line);
        }
    }
    
    // Print rendered output for manual inspection
    eprintln!("\n=== RENDERED AGENT PANEL ===");
    eprintln!("{}", full_output);
    eprintln!("=== END ===\n");
}
