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
        },
    ];
    
    // Create remote endpoint (68电脑) with agents in "infinite-canvas2" workspace
    let mut remote_snapshot = snapshot();
    remote_snapshot.focused_workspace_id = Some("ws_remote".into());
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
        
        // Render agent panel using the multi-endpoint aggregated path with tab grouping
        let mut agent_scroll = state.agent_scroll;
        let mut hits = ShellHitMap::default();
        let collapsed_tab_groups = std::collections::HashSet::new();
        super::endpoint_agents::render_agent_panel_with_tab_groups(
            buffer,
            area,
            &state.endpoints,
            &state.active_endpoint_id,
            &state.config,
            &mut agent_scroll,
            &mut hits,
            &collapsed_tab_groups,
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
    
    // Verify: should ONLY show agents from focused workspace "infinite-canvas2" (ws_remote)
    // Should NOT show local workspace "Style Feed Prototype" agents
    assert!(!full_output.contains("Style Feed Prototype"), 
        "Should NOT show unfocused local workspace\nRendered:\n{}", full_output);
    assert!(!full_output.contains("glow-ui"), 
        "Should NOT show agents from unfocused workspace\nRendered:\n{}", full_output);
    assert!(!full_output.contains("style-feed"), 
        "Should NOT show agents from unfocused workspace\nRendered:\n{}", full_output);
    
    // Should show remote workspace agents
    assert!(full_output.contains("infinite-canvas2") || full_output.contains("68电脑"), 
        "Should show focused remote workspace\nRendered:\n{}", full_output);
    assert!(full_output.contains("dev1"), 
        "Should show agent from focused workspace\nRendered:\n{}", full_output);
    assert!(full_output.contains("design-g1"), 
        "Should show agent from focused workspace\nRendered:\n{}", full_output);
    
    // Should show tab group headers with collapse icons
    assert!(full_output.contains("▼") || full_output.contains("▶"), 
        "Should show tab group header with collapse icon\nRendered:\n{}", full_output);
    // Chinese tab label "设计组" appears (may have spacing issues due to CJK width calculations)
    assert!(full_output.contains("设"), 
        "Should show Chinese tab label characters\nRendered:\n{}", full_output);
    
    // Should show agent kind labels " · Codex" and " · Claude"
    assert!(full_output.contains("· Codex") || full_output.contains("·Codex"), 
        "Should show agent kind Codex\nRendered:\n{}", full_output);
    assert!(full_output.contains("· Claude") || full_output.contains("·Claude"), 
        "Should show agent kind Claude\nRendered:\n{}", full_output);
    
    // Print rendered output for manual inspection
    eprintln!("\n=== RENDERED AGENT PANEL ===");
    eprintln!("{}", full_output);
    eprintln!("=== END ===\n");
}
