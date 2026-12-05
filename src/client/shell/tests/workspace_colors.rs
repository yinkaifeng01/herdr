use super::*;

#[test]
fn workspace_colors_uses_local_workspace_label() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("my-workspace".to_string(), "blue".to_string());
    
    let color = config.workspace_color(None, "my-workspace");
    assert!(color.is_some());
    assert_eq!(color.unwrap(), ratatui::style::Color::Blue);
}

#[test]
fn workspace_colors_uses_remote_machine_prefix() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("machine1 · workspace-a".to_string(), "green".to_string());
    
    let color = config.workspace_color(Some("machine1"), "workspace-a");
    assert!(color.is_some());
    assert_eq!(color.unwrap(), ratatui::style::Color::Green);
}

#[test]
fn workspace_colors_remote_falls_back_to_plain_name() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("workspace-b".to_string(), "yellow".to_string());
    
    // Remote lookup with no machine-specific key should fall back to plain name
    let color = config.workspace_color(Some("machine2"), "workspace-b");
    assert!(color.is_some());
    assert_eq!(color.unwrap(), ratatui::style::Color::Yellow);
}

#[test]
fn workspace_colors_id_collision_across_machines() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    // User configures different colors for same workspace name on different machines
    config.workspace_colors.insert("local-machine · project".to_string(), "red".to_string());
    config.workspace_colors.insert("remote-machine · project".to_string(), "blue".to_string());
    config.workspace_colors.insert("project".to_string(), "green".to_string());
    
    // Local machine's project should get red
    let local_color = config.workspace_color(Some("local-machine"), "project");
    assert_eq!(local_color.unwrap(), ratatui::style::Color::Red);
    
    // Remote machine's project should get blue
    let remote_color = config.workspace_color(Some("remote-machine"), "project");
    assert_eq!(remote_color.unwrap(), ratatui::style::Color::Blue);
    
    // Plain name without machine should get green
    let plain_color = config.workspace_color(None, "project");
    assert_eq!(plain_color.unwrap(), ratatui::style::Color::Green);
}

#[test]
fn workspace_colors_ignores_workspace_id() {
    let mut config = ClientShellConfig::from_config(&crate::config::Config::default());
    config.workspace_colors.insert("my-workspace".to_string(), "cyan".to_string());
    
    // Passing workspace ID (like "w3") should NOT match
    let color = config.workspace_color(None, "w3");
    assert!(color.is_none());
    
    // Passing workspace label should match
    let color = config.workspace_color(None, "my-workspace");
    assert!(color.is_some());
    assert_eq!(color.unwrap(), ratatui::style::Color::Cyan);
}
