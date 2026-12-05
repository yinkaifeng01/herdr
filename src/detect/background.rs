//! Background-task detection, orthogonal to agent state.
//!
//! Some agents keep running background work (shells, terminals, sub-agents)
//! after their own turn has finished. The agent itself is idle and can accept
//! new work, but the user still wants to know that something is running. This
//! module reads the same live bottom-of-buffer snapshot as state detection and
//! extracts the number of background tasks the agent's own chrome reports.
//!
//! The signal is built in (it does not depend on remote manifest updates) and
//! is only read from agent-owned chrome regions:
//!
//! - Claude Code: the footer below the prompt box, e.g.
//!   `⏵⏵ auto mode on · 2 shells · ↓ to manage`, plus the activity line
//!   `* Waiting for 2 background agents to finish` above the prompt box.
//! - Codex: the status line `1 background terminal running · /ps to view ·
//!   /stop to close`.

use std::sync::LazyLock;

use regex::Regex;

use super::Agent;

/// Claude footer segment: `· 2 shells ·`, `1 shell · ↓ to manage`, `· 1 background task`.
static CLAUDE_FOOTER_SHELLS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|·)\s*([1-9]\d{0,3})\s+(?:shells?|background\s+tasks?)\s*(?:·|$)")
        .expect("valid regex")
});

/// Claude activity line emitted while waiting on background agents.
static CLAUDE_BACKGROUND_AGENTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*[\x{002A}\x{00B7}\x{2722}\x{2733}\x{2736}\x{273B}\x{273D}]\s+Waiting for ([1-9]\d{0,3}) background agents? to finish",
    )
    .expect("valid regex")
});

/// Codex status line: `1 background terminal running · /ps to view · /stop to close`.
static CODEX_BACKGROUND_TERMINALS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[•◦·]\s*)?([1-9]\d{0,3})\s+background\s+terminals?\s+running\s*(?:·|$)")
        .expect("valid regex")
});

const CODEX_STATUS_SCAN_LINES: usize = 10;
const CLAUDE_ACTIVITY_SCAN_LINES: usize = 12;

/// Number of background tasks the agent reports on its live screen, or `None`
/// when no background work is visible (or the agent is not supported).
pub fn detect_background_tasks(agent: Option<Agent>, screen: &str) -> Option<u32> {
    let total = match agent? {
        Agent::Claude => claude_background_tasks(screen),
        Agent::Codex => codex_background_tasks(screen),
        _ => 0,
    };
    (total > 0).then_some(total)
}

fn is_horizontal_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.chars().count() >= 3 && trimmed.chars().all(|ch| ch == '─' || ch == '━')
}

fn capture_count(regex: &Regex, line: &str) -> u32 {
    regex
        .captures(line)
        .and_then(|captures| captures.get(1))
        .and_then(|count| count.as_str().parse::<u32>().ok())
        .unwrap_or(0)
}

fn claude_background_tasks(screen: &str) -> u32 {
    let lines: Vec<&str> = screen.lines().collect();
    let Some(last_rule) = lines.iter().rposition(|line| is_horizontal_rule(line)) else {
        return 0;
    };
    // The footer below the prompt box is agent chrome; the prompt body above
    // the last rule is user-editable text and must not be scanned.
    let shells = lines[last_rule + 1..]
        .iter()
        .map(|line| capture_count(&CLAUDE_FOOTER_SHELLS, line))
        .max()
        .unwrap_or(0);

    // Activity line sits directly above the prompt box top border.
    let prompt_top = lines[..last_rule]
        .iter()
        .rposition(|line| is_horizontal_rule(line));
    let agents = prompt_top
        .map(|top| {
            lines[..top]
                .iter()
                .rev()
                .filter(|line| !line.trim().is_empty())
                .take(CLAUDE_ACTIVITY_SCAN_LINES)
                .map(|line| capture_count(&CLAUDE_BACKGROUND_AGENTS, line))
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);

    shells.saturating_add(agents)
}

fn codex_background_tasks(screen: &str) -> u32 {
    screen
        .lines()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(CODEX_STATUS_SCAN_LINES)
        .map(|line| capture_count(&CODEX_BACKGROUND_TERMINALS, line))
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str =
        "───────────────────────────────────────────────────────────────────────────";

    fn claude_screen(footer: &str) -> String {
        format!(
            "⏺ Done.\n\n{RULE}\n❯ \n{RULE}\n  ● herdr-fork  Opus 5.5 · cursor/workspace-features-9ed8\n  {footer}\n"
        )
    }

    #[test]
    fn claude_footer_with_plural_shells_reports_count() {
        let screen = claude_screen("⏵⏵ auto mode on · 2 shells · ↓ to manage");
        assert_eq!(
            detect_background_tasks(Some(Agent::Claude), &screen),
            Some(2)
        );
    }

    #[test]
    fn claude_footer_with_single_shell_reports_one() {
        let screen = claude_screen("⏵⏵ auto mode on · 1 shell · ↓ to manage");
        assert_eq!(
            detect_background_tasks(Some(Agent::Claude), &screen),
            Some(1)
        );
        let screen = claude_screen("1 shell · ↓ to manage");
        assert_eq!(
            detect_background_tasks(Some(Agent::Claude), &screen),
            Some(1)
        );
    }

    #[test]
    fn claude_footer_without_shells_reports_none() {
        let screen = claude_screen("⏵⏵ auto mode on (shift+tab to cycle)");
        assert_eq!(detect_background_tasks(Some(Agent::Claude), &screen), None);
        let screen = claude_screen("⏵⏵ auto mode on (shift+tab to cycle) · esc to interrupt");
        assert_eq!(detect_background_tasks(Some(Agent::Claude), &screen), None);
    }

    #[test]
    fn claude_prompt_text_cannot_impersonate_shell_footer() {
        let screen = format!(
            "⏺ Done.\n\n{RULE}\n❯ · 3 shells · please\n{RULE}\n  ⏵⏵ auto mode on (shift+tab to cycle)\n"
        );
        assert_eq!(detect_background_tasks(Some(Agent::Claude), &screen), None);
    }

    #[test]
    fn claude_waiting_for_background_agents_is_counted() {
        let screen = format!(
            "⏺ Launched agents.\n\n✻ Waiting for 3 background agents to finish\n\n{RULE}\n❯ \n{RULE}\n  ⏵⏵ auto mode on · 1 shell · ↓ to manage\n"
        );
        assert_eq!(
            detect_background_tasks(Some(Agent::Claude), &screen),
            Some(4)
        );
    }

    #[test]
    fn codex_background_terminal_status_reports_count() {
        let screen = "• Ran cargo test\n\n  1 background terminal running · /ps to view · /stop to close\n\n› Ask Codex to do anything\n\n  GPT-6.2-Sol medium · ~\\proj\n";
        assert_eq!(detect_background_tasks(Some(Agent::Codex), screen), Some(1));
        let screen = "  3 background terminals running · /ps to view · /stop to close\n› Ask Codex to do anything\n";
        assert_eq!(detect_background_tasks(Some(Agent::Codex), screen), Some(3));
    }

    #[test]
    fn codex_idle_footer_reports_none() {
        let screen = "› Ask Codex to do anything\n───────\n  GPT-6.2-Sol medium · ~\\Downloads\\Style Feed Prototype\n  ← for agents · ? for shortcuts                 ⚠ 7 warnings · f2 to view\n";
        assert_eq!(detect_background_tasks(Some(Agent::Codex), screen), None);
        let screen = "• No background terminals running.\n› Ask Codex to do anything\n";
        assert_eq!(detect_background_tasks(Some(Agent::Codex), screen), None);
    }

    #[test]
    fn unsupported_or_missing_agent_reports_none() {
        let screen = claude_screen("⏵⏵ auto mode on · 2 shells · ↓ to manage");
        assert_eq!(detect_background_tasks(None, &screen), None);
        assert_eq!(detect_background_tasks(Some(Agent::Pi), &screen), None);
    }
}
