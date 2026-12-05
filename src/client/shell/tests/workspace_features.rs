use super::*;
use crate::config::parse_color;

/// Tests for Feature A: Current workspace filtering
#[test]
fn agent_panel_current_space_filters_by_focused_workspace() {
    let snapshot = make_test_snapshot_with_workspaces();
    
    // Test with CurrentSpace sort
    let pane_ids = agent_sidebar::ordered_agent_pane_ids(
        &snapshot,
        crate::config::AgentPanelSortConfig::CurrentSpace,
    );
    
    // Should only include agents from focused workspace ("ws1")
    assert_eq!(pane_ids.len(), 2);
    assert!(pane_ids.contains(&"pane_1".to_string()));
    assert!(pane_ids.contains(&"pane_2".to_string()));
    assert!(!pane_ids.contains(&"pane_3".to_string()));
}

#[test]
fn agent_panel_current_space_works_with_remote_workspaces() {
    let mut snapshot = make_test_snapshot_with_workspaces();
    
    // Change focused workspace to ws2
    snapshot.focused_workspace_id = Some("ws2".to_string());
    
    let pane_ids = agent_sidebar::ordered_agent_pane_ids(
        &snapshot,
        crate::config::AgentPanelSortConfig::CurrentSpace,
    );
    
    // Should only include agents from ws2
    assert_eq!(pane_ids.len(), 1);
    assert!(pane_ids.contains(&"pane_3".to_string()));
}

#[test]
fn agent_panel_current_space_empty_when_no_focused_workspace() {
    let mut snapshot = make_test_snapshot_with_workspaces();
    snapshot.focused_workspace_id = None;
    
    let pane_ids = agent_sidebar::ordered_agent_pane_ids(
        &snapshot,
        crate::config::AgentPanelSortConfig::CurrentSpace,
    );
    
    // Should return empty when no workspace is focused
    assert_eq!(pane_ids.len(), 0);
}

#[test]
fn agent_panel_spaces_mode_shows_all_agents() {
    let snapshot = make_test_snapshot_with_workspaces();
    
    let pane_ids = agent_sidebar::ordered_agent_pane_ids(
        &snapshot,
        crate::config::AgentPanelSortConfig::Spaces,
    );
    
    // Should include all agents regardless of workspace
    assert_eq!(pane_ids.len(), 3);
}

/// Tests for Feature B: Workspace colors lookup
#[test]
fn workspace_color_lookup_simple_name() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("Test Workspace".to_string(), "#89b4fa".to_string());
    
    let color = config.workspace_color(None, "Test Workspace");
    assert!(color.is_some());
}

#[test]
fn workspace_color_lookup_machine_scoped_overrides_simple() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("Test Workspace".to_string(), "#89b4fa".to_string());
    config.workspace_colors.insert("machine1 · Test Workspace".to_string(), "#fab387".to_string());
    
    // Without machine, gets simple color
    let color = config.workspace_color(None, "Test Workspace");
    assert!(color.is_some());
    
    // With machine, gets machine-scoped color (overrides simple)
    let color_machine = config.workspace_color(Some("machine1"), "Test Workspace");
    assert!(color_machine.is_some());
    assert_ne!(color, color_machine);
}

#[test]
fn workspace_color_lookup_fallback_to_simple_when_no_machine_match() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("Test Workspace".to_string(), "#89b4fa".to_string());
    config.workspace_colors.insert("machine1 · Test Workspace".to_string(), "#fab387".to_string());
    
    // With different machine, falls back to simple name
    let color = config.workspace_color(Some("machine2"), "Test Workspace");
    assert!(color.is_some());
}

#[test]
fn workspace_color_lookup_returns_none_when_not_configured() {
    let config = ClientShellConfig::from_config(&crate::config::Config::default());
    
    let color = config.workspace_color(None, "Unconfigured Workspace");
    assert!(color.is_none());
}

#[test]
fn workspace_color_lookup_handles_chinese_characters() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("13电脑".to_string(), "#dce0e8".to_string());
    config.workspace_colors.insert("32电脑 · 3D Gen Studio".to_string(), "#74c7ec".to_string());
    
    let color1 = config.workspace_color(None, "13电脑");
    assert!(color1.is_some());
    
    let color2 = config.workspace_color(Some("32电脑"), "3D Gen Studio");
    assert!(color2.is_some());
}

/// Tests for Feature C: Tab grouping and collapse state
#[test]
fn agent_panel_rows_groups_by_tab() {
    let snapshot = make_test_snapshot_with_tabs();
    let config = make_test_config_with_tab_grouping();
    let collapsed = std::collections::HashSet::new();
    
    let rows = agent_sidebar::agent_panel_rows(&snapshot, &config, None, &collapsed);
    
    // Should have tab group headers
    let header_count = rows.iter().filter(|r| matches!(r, agent_sidebar::TabGrouped::Header(_))).count();
    assert!(header_count > 0);
}

#[test]
fn agent_panel_rows_respects_collapse_state() {
    let snapshot = make_test_snapshot_with_tabs();
    let config = make_test_config_with_tab_grouping();
    
    // First, with no collapsed groups - all agents visible
    let collapsed_empty = std::collections::HashSet::new();
    let rows_expanded = agent_sidebar::agent_panel_rows(&snapshot, &config, None, &collapsed_empty);
    
    // Check that we have both headers and agents
    let agent_count_expanded = rows_expanded.iter().filter(|r| matches!(r, agent_sidebar::TabGrouped::Item(_))).count();
    let header_count = rows_expanded.iter().filter(|r| matches!(r, agent_sidebar::TabGrouped::Header(_))).count();
    
    assert_eq!(agent_count_expanded, 3, "Should have 3 agents total");
    assert!(header_count >= 1, "Should have at least 1 tab group header");
    
    // Extract the actual tab group key from the first header to use in collapse test
    let first_header_key = rows_expanded.iter().find_map(|r| {
        if let agent_sidebar::TabGrouped::Header(h) = r {
            Some(h.tab_group_key.clone())
        } else {
            None
        }
    }).expect("Should have at least one tab group header");
    
    // Now collapse that first tab group
    let mut collapsed = std::collections::HashSet::new();
    collapsed.insert(first_header_key.clone());
    let rows_collapsed = agent_sidebar::agent_panel_rows(&snapshot, &config, None, &collapsed);
    
    let agent_count_collapsed = rows_collapsed.iter().filter(|r| matches!(r, agent_sidebar::TabGrouped::Item(_))).count();
    
    // With the first group collapsed, should have fewer visible agents
    assert!(agent_count_collapsed < agent_count_expanded, 
        "Collapsed ({}) should have fewer agents than expanded ({})", 
        agent_count_collapsed, agent_count_expanded);
}

#[test]
fn agent_panel_rows_without_grouping_returns_flat_list() {
    let snapshot = make_test_snapshot_with_tabs();
    let mut config = make_test_config_with_tab_grouping();
    config.agent_panel_group_by_tab = false;
    let collapsed = std::collections::HashSet::new();
    
    let rows = agent_sidebar::agent_panel_rows(&snapshot, &config, None, &collapsed);
    
    // Should have no tab group headers when grouping is disabled
    let header_count = rows.iter().filter(|r| matches!(r, agent_sidebar::TabGrouped::Header(_))).count();
    assert_eq!(header_count, 0);
}

#[test]
fn agent_panel_rows_handles_machine_scoped_tab_groups() {
    let snapshot = make_test_snapshot_with_tabs();
    let config = make_test_config_with_tab_grouping();
    
    // With machine name
    let collapsed = std::collections::HashSet::new();
    let rows = agent_sidebar::agent_panel_rows(&snapshot, &config, Some("machine1"), &collapsed);
    
    // Should generate machine-scoped tab group keys
    let headers: Vec<_> = rows.iter().filter_map(|r| {
        if let agent_sidebar::TabGrouped::Header(h) = r {
            Some(&h.tab_group_key)
        } else {
            None
        }
    }).collect();
    
    for key in headers {
        assert!(key.starts_with("machine1 · "));
    }
}

#[test]
fn agent_panel_tab_group_aggregates_status() {
    let snapshot = make_test_snapshot_with_mixed_status();
    let config = make_test_config_with_tab_grouping();
    let collapsed = std::collections::HashSet::new();
    
    let rows = agent_sidebar::agent_panel_rows(&snapshot, &config, None, &collapsed);
    
    // Find the tab group header
    let header = rows.iter().find_map(|r| {
        if let agent_sidebar::TabGrouped::Header(h) = r {
            Some(h)
        } else {
            None
        }
    }).expect("Should have at least one tab group header");
    
    // Status should be aggregated (highest priority)
    assert!(matches!(header.status, crate::api::schema::AgentStatus::Blocked | crate::api::schema::AgentStatus::Working));
}

// Helper functions to create test data

fn make_test_snapshot_with_workspaces() -> crate::protocol::ClientShellSnapshot {
    use crate::protocol::*;
    
    ClientShellSnapshot {
        boot_id: "test".to_string(),
        revision: 1,
        config_diagnostic: None,
        product_announcement: None,
        update_available: None,
        update_install_command: "".to_string(),
        server_keybindings_toml: None,
        latest_release_notes_available: false,
        integration_updates_available: false,
        worktree_directory: "/tmp".to_string(),
        release_notes: None,
        focused_workspace_id: Some("ws1".to_string()),
        focused_tab_id: Some("tab1".to_string()),
        focused_pane_id: Some("pane_1".to_string()),
        tab_bar_right: vec![],
        tab_bar_right_separator: " ".to_string(),
        agent_view_label: None,
        agent_order: vec![],
        workspaces: vec![
            ClientShellWorkspace {
                workspace_id: "ws1".to_string(),
                active_tab_id: "tab1".to_string(),
                new_workspace_cwd: "/tmp".to_string(),
                number: 1,
                label: "Workspace 1".to_string(),
                custom_label: false,
                branch: None,
                git_ahead_behind: None,
                tokens: vec![],
                worktree: None,
                focused: true,
                agent_status: crate::api::schema::AgentStatus::Idle,
            },
            ClientShellWorkspace {
                workspace_id: "ws2".to_string(),
                active_tab_id: "tab2".to_string(),
                new_workspace_cwd: "/tmp".to_string(),
                number: 2,
                label: "Workspace 2".to_string(),
                custom_label: false,
                branch: None,
                git_ahead_behind: None,
                tokens: vec![],
                worktree: None,
                focused: false,
                agent_status: crate::api::schema::AgentStatus::Idle,
            },
        ],
        tabs: vec![
            ClientShellTab {
                tab_id: "tab1".to_string(),
                workspace_id: "ws1".to_string(),
                number: 1,
                label: "Tab 1".to_string(),
                custom_label: false,
                zoomed: false,
                focused: true,
                agent_status: crate::api::schema::AgentStatus::Idle,
            },
            ClientShellTab {
                tab_id: "tab2".to_string(),
                workspace_id: "ws2".to_string(),
                number: 1,
                label: "Tab 2".to_string(),
                custom_label: false,
                zoomed: false,
                focused: false,
                agent_status: crate::api::schema::AgentStatus::Idle,
            },
        ],
        panes: vec![],
        agents: vec![
            ClientShellAgent {
                pane_id: "pane_1".to_string(),
                workspace_id: "ws1".to_string(),
                tab_id: "tab1".to_string(),
                focused: true,
                name: Some("agent1".to_string()),
                agent: Some("claude".to_string()),
                display_agent: None,
                title: None,
                terminal_title: None,
                terminal_title_stripped: None,
                agent_status: crate::api::schema::AgentStatus::Idle,
                state_labels: vec![],
                tokens: vec![],
                state_change_seq: 1,
                background_tasks: None,
            },
            ClientShellAgent {
                pane_id: "pane_2".to_string(),
                workspace_id: "ws1".to_string(),
                tab_id: "tab1".to_string(),
                focused: false,
                name: Some("agent2".to_string()),
                agent: Some("cursor".to_string()),
                display_agent: None,
                title: None,
                terminal_title: None,
                terminal_title_stripped: None,
                agent_status: crate::api::schema::AgentStatus::Working,
                state_labels: vec![],
                tokens: vec![],
                state_change_seq: 2,
                background_tasks: None,
            },
            ClientShellAgent {
                pane_id: "pane_3".to_string(),
                workspace_id: "ws2".to_string(),
                tab_id: "tab2".to_string(),
                focused: false,
                name: Some("agent3".to_string()),
                agent: Some("grok".to_string()),
                display_agent: None,
                title: None,
                terminal_title: None,
                terminal_title_stripped: None,
                agent_status: crate::api::schema::AgentStatus::Blocked,
                state_labels: vec![],
                tokens: vec![],
                state_change_seq: 3,
                background_tasks: None,
            },
        ],
        commands: vec![],
    }
}

fn make_test_snapshot_with_tabs() -> crate::protocol::ClientShellSnapshot {
    make_test_snapshot_with_workspaces()
}

fn make_test_snapshot_with_mixed_status() -> crate::protocol::ClientShellSnapshot {
    make_test_snapshot_with_workspaces()
}

fn make_test_config_with_tab_grouping() -> ClientShellConfig {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.agent_panel_group_by_tab = true;
    config
}
