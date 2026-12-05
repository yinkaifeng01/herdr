# Workspace-Centric Agent Panel Features Configuration

This document describes the three new features added to Herdr for enhanced workspace and agent panel management.

## Feature A: Current Workspace Only Mode

Show only agents from the currently selected/focused workspace in the agent panel.

### Configuration

```toml
[ui]
# Options: "spaces" (default), "priority", "current_space"
# Aliases: "workspaces" = "spaces", "current_workspace" = "current_space"
agent_panel_sort = "current_space"
```

### Behavior

- When `agent_panel_sort = "current_space"`, the agent panel shows only agents from the currently focused workspace
- Switching workspaces updates the panel to show that workspace's agents
- Works with remote machines: selecting a remote workspace shows only that remote's agents
- The header shows "current" as the sort label
- Click the header label to cycle between: spaces → priority → current → spaces

## Feature B: Per-Workspace Colors

Assign custom colors to workspaces for pane borders, tab bars, and sidebar highlighting.

### Configuration

```toml
[ui.workspace_colors]
# Simple workspace name mapping
"SuperStylist_my_f2u" = "#89b4fa"
"Gymnastics_UI" = "#fab387"
"SuperStylist2" = "#cba6f7"
"Gymnastics2024" = "#94e2d5"
"Style Feed Prototype" = "#f5c2e7"

# Machine-scoped workspace colors (overrides simple name)
"68电脑 · infinite-canvas2" = "#d2a679"
"13电脑" = "#dce0e8"
"32电脑 · 3D Gen Studio" = "#74c7ec"
```

### Behavior

- When a workspace has a configured color, it's used for:
  - Focused pane borders and frames
  - Agent labels on pane borders (when enabled)
  - Active tab accent in tab bar
  - Workspace name in sidebar spaces list
  - Agent rows in the agent panel for that workspace
- Workspaces without configured colors use the global theme accent color
- Terminal content inside panes is never altered
- Existing `[ui.sidebar.*]` token rules continue to work and can override workspace colors

### Color Format

Colors must be specified as hex values: `#RRGGBB` (e.g., `#89b4fa`)

## Feature C: Collapsible Tab Groups in Agent Panel

Group agents by tab with collapsible headers in the agent panel.

### Configuration

```toml
[ui]
# Enable tab grouping (default: false)
agent_panel_group_by_tab = true
```

### Behavior

When enabled:
- Agents are grouped by tab within each workspace
- Each tab group shows:
  - Tab group header with tab name
  - Agent count in that tab
  - Rolled-up status icon (highest priority status of agents in the tab)
- Tab groups can be collapsed/expanded:
  - Mouse: click on the tab group header
  - Keyboard: in navigate mode, navigate to the header and press Enter
- Collapsed state persists across Herdr sessions (stored in client preferences)
- When collapsed, agents in that tab are hidden
- When expanded, agent rows no longer repeat workspace/tab information
- Works with both "spaces" and "current_space" sort modes
- Tab headers can use workspace colors when configured

### Tab Group Key Format

Tab groups are identified by: `machine · workspace · tab` or `workspace · tab`

This key is used to persist collapse state across sessions.

## Combined Example Configuration

```toml
[ui]
# Show only current workspace agents
agent_panel_sort = "current_space"

# Enable tab grouping
agent_panel_group_by_tab = true

# Per-workspace colors
[ui.workspace_colors]
"SuperStylist_my_f2u" = "#89b4fa"
"Gymnastics_UI" = "#fab387"
"SuperStylist2" = "#cba6f7"
"Gymnastics2024" = "#94e2d5"
"Style Feed Prototype" = "#f5c2e7"
"68电脑 · infinite-canvas2" = "#d2a679"
"13电脑" = "#dce0e8"
"32电脑 · 3D Gen Studio" = "#74c7ec"
```

## Hot Reload Support

All these settings support hot-reload via the config reload command (prefix + Shift + R by default):
- `agent_panel_sort` changes take effect immediately
- `agent_panel_group_by_tab` changes take effect immediately
- `workspace_colors` changes apply to newly focused panes and workspace switches

## Protocol Compatibility

These features are client-side UI enhancements that do not change the wire protocol. They are fully compatible with:
- Stock v0.9.5 servers (remote machines)
- Mixed client/server versions
- All existing configurations

## Binary Replacement

Replacing the Herdr binary with this version:
- **Local Windows**: Replace `herdr.exe`, restart the herdr server (server restart), panes and agents survive
- **Remote SSH machines**: No update needed if running stock v0.9.5 (client-side features only)
- **Local Unix/macOS**: Replace the binary, restart herdr server

## Files Changed

- `src/config/model.rs`: Added config fields
- `src/app/state.rs`: Added `AgentPanelSort::CurrentSpace`
- `src/app/mod.rs`: Updated sort config mapping
- `src/client/shell/agent_sidebar.rs`: Implemented filtering and tab grouping
- `src/client/shell/mouse.rs`: Updated sort toggle cycle
- `src/client/shell/preferences.rs`: Added `collapsed_tab_groups` persistence
- `src/client/shell/state.rs`: Added state fields
- `src/client/shell/config.rs`: Added `workspace_color()` method and config propagation
- `src/main.rs`: Updated default config documentation

## Testing Notes

The implementation includes:
- Config parsing and validation
- State management and persistence
- UI filtering logic
- Color lookup with machine scoping fallback

Manual testing recommended:
- Verify agent filtering in current_space mode
- Test workspace color application to borders/tabs/sidebar
- Test tab group collapse/expand and persistence
- Verify hot-reload behavior
- Test with multi-machine setups
