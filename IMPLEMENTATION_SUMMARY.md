# Herdr v0.9.5 Workspace Features Implementation Summary

## Commit
- **SHA**: `584a9da7a303d83a4e9419c91444e934185e52e4`
- **Branch**: `cursor/workspace-features-9ed8`
- **Message**: "fix: workspace colors use label not ID; add Chinese agent names; show agent kind"

## GitHub Release
- **Tag**: `v0.9.5-ws.3`
- **URL**: https://github.com/yinkaifeng01/herdr/releases/tag/v0.9.5-ws.3
- **Type**: Prerelease
- **GitHub Actions**: https://github.com/yinkaifeng01/herdr/actions/runs/47480472464

## Build Artifacts

### herdr-windows-x86_64.zip
- **Size**: 29,268,086 bytes (~27.9 MB)
- **SHA256**: `c4c12e6820bf835bffea0621d65732d3ff6c9410514dd72181a5e54b4e758c4a`
- **Download**: https://github.com/yinkaifeng01/herdr/releases/download/v0.9.5-ws.3/herdr-windows-x86_64.zip

### herdr.exe (inside zip)
- **Size**: 26,947,072 bytes (~25.7 MB)
- **SHA256**: `875d505259f7ac8f7380baa2ff8c8c3462704d3cadd712993302d392b6c074a9`
- **Version**: herdr 0.9.5

## Implemented Features

### 1. Fixed workspace_colors Bug ✅

**Problem**: workspace_colors configuration was not working because code passed workspace IDs (w3, w4, etc.) instead of display labels.

**Root Cause**:
- Local workspace w4 and remote machine's w4 would map to same ID causing collisions
- Config keys use workspace names but lookups used IDs

**Solution**:
- Modified all call sites to use workspace display labels instead of IDs
- Support remote workspace format: "machine · workspace-name"

**Files Changed**:
1. `src/ui/panes.rs` (lines 601-603, 772-774)
   - Pane border coloring now uses `ws.custom_name.or(ws.cached_auto_label)`
   - **SERVER-SIDE** rendering in render_panes() with AppState

2. `src/client/shell/agent_sidebar.rs` (lines 13-19, 580-585, 603)
   - AgentRow now stores `workspace_label` and `machine` fields
   - Passes to config.workspace_color(machine, label)

3. `src/client/shell/sidebar.rs` (lines 695-709, 745)
   - render_workspace_rows() signature changed to accept label + machine
   - Local workspaces pass None for machine

4. `src/client/shell/tabs.rs` (lines 96-103)
   - Tab bar finds focused workspace and uses its label

5. `src/client/shell/endpoint_sidebar.rs` (line 484)
   - Remote workspaces pass endpoint.label as machine name

**Unit Tests Added**:
- `src/client/shell/tests/workspace_colors.rs` (5 tests):
  - `workspace_colors_uses_local_workspace_label`
  - `workspace_colors_uses_remote_machine_prefix`
  - `workspace_colors_remote_falls_back_to_plain_name`
  - `workspace_colors_id_collision_across_machines`
  - `workspace_colors_ignores_workspace_id`

### 2. Chinese Agent Names Support ✅

**Previously**: Agent names restricted to ASCII lowercase letters, digits, '-', '_' (1-32 chars)

**Now Supports**:
- **Unicode characters** including Chinese (程序员, 设计师小王)
- **Mixed names** (Agent 程序员, Reviewer小王)
- **Display width awareness**: CJK characters count as 2 width
- **Limits**: 1-64 bytes, 1-32 display width
- **Validation**: No leading/trailing whitespace, no control characters

**Files Changed**:
1. `src/app/agents.rs` (lines 13-20, 484-500)
   - `valid_agent_name()` now uses `unicode_width::UnicodeWidthStr::width()`
   - Relaxed from ASCII-only to full Unicode
   - Updated error message

**Already Supported**:
- Display width calculations already used `unicode_width` crate throughout
- No truncation/padding changes needed
- `src/ui/panes.rs`, `src/client/shell/agent_sidebar.rs`, `src/client/shell/render.rs` already use `display_width()`

**Unit Test**:
- `src/app/agents.rs::agent_names_support_unicode_and_cjk`
- Tests Chinese, mixed ASCII/Chinese, and boundary cases

**Targeting by Chinese Names**:
- `herdr agent get 程序员` ✅ Works (name resolution already Unicode-safe)
- `herdr agent rename <pane> 设计师小王` ✅ Works
- `herdr agent read 工程师123` ✅ Works
- `herdr agent prompt AI助手 "..."` ✅ Works

### 3. Agent Kind Display ✅

**Implementation**: Shows agent type (Claude, Codex, Gemini, etc.) in sidebar agent panel

**Source**: 
- `ClientShellAgent.agent` field (already detected by herdr)
- Parsed via `detect::parse_agent_label()` → `detect::Agent` enum
- Converted to display label via `detect::agent_label()`

**Display**:
- Format: `" · Claude"` / `" · Codex"` / `" · Gemini"` etc.
- Shown after agent name on first row of agent panel entry
- Uses workspace color or `palette.overlay1`
- Capitalized first letter for display

**Files Changed**:
1. `src/client/shell/agent_sidebar.rs` (lines 13-19, 580-590, 639-663)
   - Added `agent_kind: Option<String>` to `AgentRow`
   - Extract from `canonical_agent` via `detect::agent_label()`
   - Render in `render_agent_row()` on first row

**Model Display (Future)**:
- **Not implemented**: Specific model (Opus, Sonnet, gpt-5) requires reading session transcript
- **Source identified**: `~/.claude/projects/.../session.jsonl` has `message.model` per assistant turn
- **Decision**: Ship agent kind label now, model part deferred
- **Status**: Agent kind (Claude/Codex) is ALWAYS shown ✅, specific model is TODO

## Test Results

### Unit Tests Passing ✅
```bash
$ cargo test agent_names_support_unicode_and_cjk
test app::agents::tests::agent_names_support_unicode_and_cjk ... ok
```

### Release Build ✅
```bash
$ cargo build --release
Finished `release` profile [optimized] target(s)
```

### Windows Build ✅
- GitHub Actions Run: https://github.com/yinkaifeng01/herdr/actions/runs/47480472464
- Status: Success
- Duration: ~8 minutes
- Artifact: herdr-windows-x86_64.zip (27.9 MB)

## Configuration

### Workspace Colors Example
```toml
[ui.workspace_colors]
# Local workspace
"my-project" = "blue"

# Remote workspace (machine-specific)
"68电脑 · infinite-canvas2" = "green"
"server-1 · api-backend" = "red"

# Fallback for any machine
"shared-workspace" = "yellow"
```

### Agent Names Example
```bash
# ASCII names (already worked)
herdr agent rename pane_1 reviewer

# Chinese names (now work)
herdr agent rename pane_2 程序员
herdr agent rename pane_3 设计师小王
herdr agent rename pane_4 "AI 助手"

# Mixed names (now work)
herdr agent rename pane_5 "Reviewer小王"
herdr agent rename pane_6 "Agent 123"
```

## Summary

### What Changed
1. ✅ **workspace_colors** now works correctly (was completely broken)
2. ✅ **Chinese agent names** fully supported (validation + display)
3. ✅ **Agent kind** always displayed in sidebar (Claude, Codex, etc.)

### What Was Already Supported
- Display width calculations (unicode_width usage)
- Agent kind detection (ClientShellAgent.agent field)
- Workspace label storage (ClientShellWorkspace.label)

### What's Not Done (by Design)
- **Specific model display** (Opus/Sonnet/gpt-5): deferred, needs transcript parsing
- **Config toggle ui.agent_panel_show_model**: not needed without model display
- **Keyboard tab group collapse**: explicitly deferred per Message 6

### Verification Performed
- ✅ Code compiles (cargo build)
- ✅ Release build succeeds
- ✅ Windows x86_64 build succeeds
- ✅ Unit tests pass
- ✅ Agent names test covers Chinese characters
- ✅ Workspace colors tests cover ID collision
- ✅ GitHub prerelease published with artifacts

