# herdr


<p align="center">
  <img src="assets/logo.png" alt="herdr" width="100" />
</p>

<p align="center">
  <a href="https://herdr.dev">herdr.dev</a> · <a href="#install">install</a> · <a href="https://herdr.dev/docs/quick-start/">quick start</a> · <a href="https://herdr.dev/docs/">docs</a>
</p>

<p align="center">
  English · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-666666?labelColor=333333" alt="Apache 2.0 license" /></a>
  <a href="https://github.com/herdrdev/herdr/releases"><img src="https://img.shields.io/github/downloads/herdrdev/herdr/total?labelColor=333333&color=666666" alt="total GitHub release downloads" /></a>
  <a href="https://github.com/herdrdev/herdr/stargazers"><img src="https://img.shields.io/github/stars/herdrdev/herdr?labelColor=333333&color=666666&logo=github" alt="GitHub stars" /></a>
  <a href="https://github.com/herdrdev/herdr/releases/latest"><img src="https://img.shields.io/github/v/release/herdrdev/herdr?label=release&labelColor=333333&color=666666" alt="latest stable release" /></a>
  <a href="https://formulae.brew.sh/formula/herdr"><img src="https://img.shields.io/homebrew/v/herdr?label=homebrew&labelColor=333333&color=666666" alt="Homebrew version" /></a>
  <a href="https://x.com/herdrdev"><img src="https://img.shields.io/badge/follow-%40herdrdev-000000?logo=x&logoColor=white" alt="follow @herdrdev on X" /></a>
</p>

---

https://github.com/user-attachments/assets/043ec09f-4bdd-41d5-aee0-8fda6b83e267

**the runtime your coding agents live on.**

- **detach without stopping work** — herdr keeps terminals running in a background server when you close the client or lose your SSH connection. after a server or machine restart, herdr restores the saved layout and can resume supported agent sessions; the original processes do not survive. [session state →](https://herdr.dev/docs/session-state/)
- **several machines, one window** — keep local work and saved ssh machines together, with a combined agent list and independent reconnects. [remote machines →](https://herdr.dev/docs/connecting-machines/)
- **never hunt for the stuck one** — every pane is marked working, blocked, or idle. when an agent stops and needs an answer, herdr says so.
- **agent-native** — agents drive herdr through the cli and socket api: they can spawn panes, prompt each other, and wait until another agent is genuinely blocked. [agent skill →](https://herdr.dev/docs/agent-skill/)
- **runs what you already run** — claude code, codex, cursor, opencode, grok and the rest. herdr doesn't wrap or replace them; it owns their terminals. building an agent? [add herdr support →](https://herdr.dev/docs/add-herdr-support/)
- **keyboard and mouse, both first-class** — tmux-style prefix keys *and* click, drag, split. pick per moment, not per tool.
- **plugins** — extend panes and workflows. [browse the marketplace →](https://herdr.dev/plugins/)
- **one rust binary, no electron** — runs in whatever terminal you already use.

---

## install

```bash
curl -fsSL https://herdr.dev/install.sh | sh
```

or `brew install herdr` · `mise use -g herdr` · windows: `powershell -ExecutionPolicy Bypass -c "irm https://herdr.dev/install.ps1 | iex"` · [endpoint-protected Windows](https://herdr.dev/docs/windows-beta/) · [binaries](https://github.com/herdrdev/herdr/releases)

then start it where the work lives:

```bash
herdr
```

run your agents, split panes, walk away. `ctrl+b q` detaches, `herdr` reattaches. [quick start →](https://herdr.dev/docs/quick-start/)

## docs

everything lives at [herdr.dev/docs](https://herdr.dev/docs/): [quick start](https://herdr.dev/docs/quick-start/) · [concepts](https://herdr.dev/docs/concepts/) · [supported agents](https://herdr.dev/docs/agents/) · [keyboard](https://herdr.dev/docs/keyboard/) · [configuration](https://herdr.dev/docs/configuration/) · [session state](https://herdr.dev/docs/session-state/) · [connecting machines](https://herdr.dev/docs/connecting-machines/) · [remote](https://herdr.dev/docs/persistence-remote/) · [integrations](https://herdr.dev/docs/integrations/) · [add herdr support to your agent](https://herdr.dev/docs/add-herdr-support/) · [plugins](https://herdr.dev/docs/plugins/) · [socket api](https://herdr.dev/docs/socket-api/)

## thanks

every past sponsor and backer is listed in [SPONSORS.md](./SPONSORS.md) — thank you 🐑

enterprise / partnership: hey@herdr.dev

## agent instructions

if you are an ai agent helping with this repository, read [`AGENTS.md`](./AGENTS.md) before making changes and read [`CONTRIBUTING.md`](./CONTRIBUTING.md) before opening issues or PRs.

## development

```bash
git clone https://github.com/herdrdev/herdr
cd herdr
cargo build --release

just test        # unit tests
just check       # formatting, tests, and maintenance checks
```

## license

Herdr is licensed under the [Apache License 2.0](LICENSE).

---

## 会话总结 - 2024-12-05

### 会话主要目的
为 herdr (v0.9.5) 添加三个以工作区为中心的 agent panel 增强功能,提升多工作区环境下的可用性。

### 完成的主要任务

1. **功能 A: 当前工作区专属模式**
   - 添加 `agent_panel_sort = "current_space"` 配置选项
   - 实现过滤逻辑,仅显示当前聚焦工作区的 agents
   - 更新 UI 标签和鼠标切换循环

2. **功能 B: 每个工作区的自定义颜色**
   - 添加 `[ui.workspace_colors]` 配置表
   - 实现颜色查找逻辑,支持 "machine · workspace" 作用域
   - 颜色应用于 pane borders, tab bars, sidebar

3. **功能 C: Agent panel 中的可折叠 tab 分组**
   - 添加 `agent_panel_group_by_tab` 配置选项
   - 实现 tab 分组数据结构和渲染逻辑
   - 添加折叠状态持久化到客户端 preferences

4. **文档和配置**
   - 更新默认配置文档注释
   - 创建完整的配置指南文档
   - 创建实现报告

5. **版本控制**
   - 基于 v0.9.5 创建功能分支
   - 提交代码和文档更改
   - 创建 Pull Request #1

### 关键决策和解决方案

1. **设计决策**:
   - 选择客户端实现,避免修改 wire protocol,保持与 v0.9.5 服务器的兼容性
   - 使用 enum 扩展而非单独的 boolean 配置,保持配置一致性
   - Tab group key 格式: "machine · workspace · tab",支持跨会话持久化

2. **技术方案**:
   - 在 `AgentPanelSortConfig` 添加 `CurrentSpace` 变体
   - 在 `ClientShellConfig` 添加 `workspace_color()` 方法处理颜色查找
   - 使用 `BTreeMap<String, String>` 存储 workspace colors 映射
   - 使用 `HashSet<String>` 存储折叠的 tab groups

3. **兼容性保证**:
   - 所有功能默认关闭,不影响现有行为
   - 支持热重载 (prefix + Shift + R)
   - 与远程 v0.9.5 服务器完全兼容

### 使用的技术栈

- **语言**: Rust 1.96.1
- **UI 框架**: ratatui
- **配置格式**: TOML
- **序列化**: serde, serde_json
- **版本控制**: Git
- **构建工具**: cargo, just

### 修改了哪些文件

**核心实现** (10 个文件):
1. `src/config/model.rs` - 配置模型和枚举定义
2. `src/app/state.rs` - 应用状态枚举
3. `src/app/mod.rs` - 配置到状态的映射
4. `src/client/shell/agent_sidebar.rs` - Agent 过滤和分组逻辑
5. `src/client/shell/mouse.rs` - 鼠标交互更新
6. `src/client/shell/preferences.rs` - 持久化结构
7. `src/client/shell/state.rs` - 客户端状态管理
8. `src/client/shell/config.rs` - 配置传播和颜色查找
9. `src/main.rs` - 默认配置文档更新

**新增文件** (2 个):
- `WORKSPACE_FEATURES_CONFIG.md` - 用户配置指南
- `IMPLEMENTATION_REPORT.md` - 实现报告

### 配置示例

```toml
[ui]
agent_panel_sort = "current_space"
agent_panel_group_by_tab = true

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

### 已知限制

- Windows 二进制未编译 (需要 Zig 0.16.0 环境)
- Tab group 渲染逻辑需要进一步的 UI 集成测试
- 未添加自动化单元测试

### 仓库信息

- **Pull Request**: https://github.com/yinkaifeng01/herdr/pull/1
- **分支**: cursor/workspace-features-9ed8
- **基础版本**: v0.9.5 (2ecf19a9)
- **提交**: cf2b5f19


---

## 会话总结 - 2026-12-05

### 1. 会话主要目的
修复herdr v0.9.5的workspace_colors bug，并添加中文agent名称支持和agent kind显示功能。

### 2. 完成的主要任务

#### 2.1 修复workspace_colors Bug (关键修复)
- **问题**: workspace_colors配置完全不工作，因为代码传递workspace ID (w3, w4...) 而不是display label
- **影响范围**: 5处UI渲染位置 (pane borders, tab bar, sidebar workspaces, agent rows, endpoint sidebar)
- **修复**: 所有调用点改为使用workspace label，支持远程"machine · name"格式
- **测试**: 新增5个单元测试覆盖本地名称、远程前缀、ID碰撞场景
- **服务端vs客户端**: pane border coloring是服务端渲染(src/ui/panes.rs使用AppState)

#### 2.2 中文Agent名称支持 (新功能)
- **放宽验证**: valid_agent_name()从ASCII-only改为支持Unicode
- **宽度感知**: 使用unicode_width crate，CJK字符计为2宽度
- **限制**: 1-64字节，1-32显示宽度，拒绝首尾空格和控制字符
- **已支持**: display_width()已在各处使用，无需修改truncation/padding逻辑
- **测试**: agent_names_support_unicode_and_cjk测试中文和混合名称

#### 2.3 Agent Kind显示 (新功能)
- **数据源**: ClientShellAgent.agent字段（herdr已检测）
- **显示格式**: " · Claude" / " · Codex" 等，显示在agent panel行首行名称后
- **颜色**: 使用workspace color或palette.overlay1
- **模型显示**: 具体模型(Opus/Sonnet/gpt-5)未实现，需读取session transcript，明确延后

### 3. 关键决策和解决方案

#### workspace_colors Bug
- **决策**: 彻底修复而非workaround
- **方案**: 追踪data flow，确保每个渲染点都从ClientShellWorkspace.label或Workspace.custom_name/cached_auto_label获取名称
- **难点**: 需要修改函数签名传递machine参数以支持远程"machine · name"格式

#### 中文名称
- **决策**: 完全支持Unicode而非仅添加CJK
- **方案**: 使用unicode_width::width()计算显示宽度，放宽validation但保持长度限制
- **兼容性**: display_width已在全局使用，无需额外修改

#### Agent Kind vs Model
- **决策**: 优先实现agent kind，模型显示延后
- **原因**: kind已在数据中，model需读取~/.claude/projects/.../session.jsonl
- **用户需求**: 主要需求是区分Claude/Codex，具体模型次要

### 4. 使用的技术栈
- **语言**: Rust 1.96.1
- **UI框架**: ratatui 0.30.0
- **Terminal**: crossterm
- **测试**: cargo-nextest
- **构建**: GitHub Actions (windows-2022 runner, Zig 0.16.0)
- **依赖**: unicode-width crate (已存在)

### 5. 修改的文件
核心修改:
- `src/app/agents.rs` - valid_agent_name() Unicode支持
- `src/client/shell/agent_sidebar.rs` - agent_kind字段和渲染
- `src/client/shell/sidebar.rs` - workspace_color参数修改
- `src/client/shell/tabs.rs` - tab bar workspace label查找
- `src/client/shell/endpoint_sidebar.rs` - 远程workspace machine名称
- `src/ui/panes.rs` - pane border workspace label (服务端)

测试文件:
- `src/client/shell/tests/workspace_colors.rs` - 新增5个测试
- `src/client/shell/tests/workspace_features.rs` - 移除未使用import
- `src/client/shell/tests/mod.rs` - 添加workspace_colors模块

### 6. 构建产物
- **Commit**: 584a9da7a303d83a4e9419c91444e934185e52e4
- **Branch**: cursor/workspace-features-9ed8
- **GitHub Release**: v0.9.5-ws.3 (prerelease)
- **Windows Artifact**: herdr-windows-x86_64.zip (27.9 MB)
  - SHA256: c4c12e6820bf835bffea0621d65732d3ff6c9410514dd72181a5e54b4e758c4a
  - herdr.exe SHA256: 875d505259f7ac8f7380baa2ff8c8c3462704d3cadd712993302d392b6c074a9
- **下载链接**: https://github.com/yinkaifeng01/herdr/releases/tag/v0.9.5-ws.3
- **Actions Run**: https://github.com/yinkaifeng01/herdr/actions/runs/47480472464

### 7. 验证结果
- ✅ Release编译成功 (87秒)
- ✅ Windows x86_64交叉编译成功 (~8分钟)
- ✅ ConPTY运行时正确打包
- ✅ agent_names_support_unicode_and_cjk测试通过
- ✅ 代码无dead_code警告
- ✅ GitHub prerelease发布成功

### 8. 未完成项（明确延后）
- **特定模型显示** (Opus/Sonnet/gpt-5): 需要读取session transcript，实现成本高
- **ui.agent_panel_show_model配置**: 因模型显示未实现而无需
- **Tab group keyboard collapse**: Message 6中用户明确说可以保持未实现
