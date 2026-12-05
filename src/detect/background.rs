//! Background-task detection, orthogonal to agent state.
//!
//! Some agents keep running background work (shells, terminals, sub-agents)
//! after their own turn has finished. The agent itself is idle and can accept
//! new work, but the user still wants to know that something is running. This
//! module reads the same live bottom-of-buffer snapshot as state detection and
//! extracts the number of background tasks the agent's *current* chrome
//! reports. It never scans transcript history: each agent's live chrome is
//! located first, and only the status/footer lines anchored to it are read.
//!
//! The signal is built in (it does not depend on remote manifest updates):
//!
//! - Claude Code: the footer directly below the live prompt box, e.g.
//!   `⏵⏵ auto mode on · 2 shells · ↓ to manage`, plus the activity line
//!   directly above the prompt box, `✻ Waiting for 2 background agents to finish`.
//! - Codex: the bottom-pane status line next to the composer,
//!   `1 background terminal running · /ps to view · /stop to close`.
//!
//! When the anchoring chrome is not on screen (transcript viewers, dialogs,
//! overlays), the result is [`BackgroundObservation::Hidden`] and callers keep
//! their previous value instead of guessing.

use std::sync::LazyLock;

use regex::Regex;

use super::Agent;

/// What the agent's live chrome says about background work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundObservation {
    /// The chrome that carries the signal is not visible; keep the last value.
    Hidden,
    /// The chrome is visible. `None`: no background work. `Some(0)`: work is
    /// running but its count could not be read. `Some(n)`: `n` tasks.
    Visible(Option<u32>),
}

/// Claude footer segment: `· 2 shells ·`, `1 shell · ↓ to manage`, `· 1 background task`.
static CLAUDE_FOOTER_TASKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|·)[ \t]*([0-9]+)[ \t]+(?:shells?|background[ \t]+tasks?)[ \t]*(?:·|$)")
        .expect("valid regex")
});

/// Claude activity line emitted while waiting on background agents.
static CLAUDE_BACKGROUND_AGENTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[ \t]*[\x{002A}\x{00B7}\x{2722}\x{2733}\x{2736}\x{273B}\x{273D}][ \t]+Waiting for ([0-9]+) background agents? to finish[ \t]*$",
    )
    .expect("valid regex")
});

/// Codex status line; the `/ps` control may wrap onto the next line.
static CODEX_BACKGROUND_TERMINALS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[ \t]*(?:[•◦·][ \t]*)?([0-9]+)[ \t]+background[ \t]+terminals?[ \t]+running[ \t]*(·[ \t]*/ps\b|·?[ \t]*$)",
    )
    .expect("valid regex")
});

/// Bottom lines considered at all; live chrome always sits at the bottom.
const TAIL_LINES: usize = 64;
/// Claude footer below the prompt box is a few lines at most.
const CLAUDE_MAX_FOOTER_LINES: usize = 4;
/// A live Claude prompt box body (wrapped input) is bounded.
const CLAUDE_MAX_PROMPT_LINES: usize = 24;
/// The Codex composer is among the last few non-empty lines.
const CODEX_COMPOSER_SCAN_LINES: usize = 12;
/// Bottom-pane rows above the composer that may carry the status line.
const CODEX_STATUS_ROWS_ABOVE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tasks {
    None,
    Count(u32),
    /// Work is running but the count did not convert into `u32`.
    Unknown,
}

impl Tasks {
    fn from_digits(digits: &str) -> Self {
        // Regexes only capture ASCII digits; conversion is still checked so an
        // overflowing count degrades to "unknown" instead of wrapping.
        match digits.parse::<u32>() {
            Ok(0) => Tasks::None,
            Ok(count) => Tasks::Count(count),
            Err(_) => Tasks::Unknown,
        }
    }

    fn capture(regex: &Regex, line: &str) -> Option<Self> {
        let digits = regex.captures(line)?.get(1)?.as_str();
        Some(Self::from_digits(digits))
    }

    fn plus(self, other: Self) -> Self {
        match (self, other) {
            (Tasks::Unknown, _) | (_, Tasks::Unknown) => Tasks::Unknown,
            (Tasks::None, other) | (other, Tasks::None) => other,
            (Tasks::Count(a), Tasks::Count(b)) => {
                a.checked_add(b).map_or(Tasks::Unknown, Tasks::Count)
            }
        }
    }

    fn into_option(self) -> Option<u32> {
        match self {
            Tasks::None => None,
            Tasks::Count(count) => Some(count),
            Tasks::Unknown => Some(0),
        }
    }
}

/// Reads the background-task count from the agent's live chrome.
pub fn observe_background_tasks(agent: Option<Agent>, screen: &str) -> BackgroundObservation {
    match agent {
        Some(Agent::Claude) => claude_background_tasks(screen),
        Some(Agent::Codex) => codex_background_tasks(screen),
        // Unsupported or absent agents never report background work.
        _ => BackgroundObservation::Visible(None),
    }
}

/// Convenience for callers that do not distinguish hidden chrome.
#[cfg(test)]
pub fn detect_background_tasks(agent: Option<Agent>, screen: &str) -> Option<u32> {
    match observe_background_tasks(agent, screen) {
        BackgroundObservation::Visible(count) => count,
        BackgroundObservation::Hidden => None,
    }
}

fn is_horizontal_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.chars().count() >= 3 && trimmed.chars().all(|ch| ch == '─' || ch == '━')
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// Bottom `TAIL_LINES` lines, oldest first, trailing blank lines dropped.
fn tail_lines(screen: &str) -> Vec<&str> {
    let mut tail: Vec<&str> = screen.lines().rev().take(TAIL_LINES).collect();
    tail.reverse();
    while tail.last().is_some_and(|line| is_blank(line)) {
        tail.pop();
    }
    tail
}

fn claude_background_tasks(screen: &str) -> BackgroundObservation {
    let lines = tail_lines(screen);
    // Live layout, bottom-up: footer, bottom rule, prompt body (`❯ …`), top rule.
    let Some(bottom_rule) = lines.iter().rposition(|line| is_horizontal_rule(line)) else {
        return BackgroundObservation::Hidden;
    };
    let footer = &lines[bottom_rule + 1..];
    if footer.iter().filter(|line| !is_blank(line)).count() > CLAUDE_MAX_FOOTER_LINES {
        return BackgroundObservation::Hidden;
    }
    let Some(top_rule) = lines[..bottom_rule]
        .iter()
        .rposition(|line| is_horizontal_rule(line))
    else {
        return BackgroundObservation::Hidden;
    };
    let body = &lines[top_rule + 1..bottom_rule];
    let prompt_is_live = body.len() <= CLAUDE_MAX_PROMPT_LINES
        && body
            .iter()
            .find(|line| !is_blank(line))
            .is_some_and(|line| line.trim_start().starts_with('❯'));
    if !prompt_is_live {
        return BackgroundObservation::Hidden;
    }

    // Only the current footer lines; the first one carrying a count wins.
    let shells = footer
        .iter()
        .find_map(|line| Tasks::capture(&CLAUDE_FOOTER_TASKS, line))
        .unwrap_or(Tasks::None);

    // Only the activity line directly above the prompt box (its `⎿` tip
    // continuation lines are skipped), never older transcript lines.
    let agents = lines[..top_rule]
        .iter()
        .rev()
        .filter(|line| !is_blank(line))
        .find(|line| !line.trim_start().starts_with('⎿'))
        .and_then(|line| Tasks::capture(&CLAUDE_BACKGROUND_AGENTS, line))
        .unwrap_or(Tasks::None);

    BackgroundObservation::Visible(shells.plus(agents).into_option())
}

fn codex_background_tasks(screen: &str) -> BackgroundObservation {
    let lines = tail_lines(screen);
    let non_empty: Vec<usize> = (0..lines.len()).filter(|&i| !is_blank(lines[i])).collect();
    // The live composer is the bottom-most `›` line near the bottom.
    let Some(composer_pos) = non_empty
        .iter()
        .rev()
        .take(CODEX_COMPOSER_SCAN_LINES)
        .position(|&i| lines[i].trim_start().starts_with('›'))
        .map(|from_bottom| non_empty.len() - 1 - from_bottom)
    else {
        return BackgroundObservation::Hidden;
    };

    // Bottom-pane rows directly above the composer, nearest first. Only the
    // composer's own top border and known live bottom-pane rows may be
    // crossed; any other row (a transcript entry, `─ Worked for …`, a second
    // rule) is the latest turn boundary and ends the scan, so a status line
    // left in older output is never read as current.
    let mut tasks = None;
    for (step, &index) in non_empty[..composer_pos]
        .iter()
        .rev()
        .take(CODEX_STATUS_ROWS_ABOVE + 1)
        .enumerate()
    {
        let line = lines[index];
        if step == 0 && is_horizontal_rule(line) {
            continue;
        }
        if let Some(found) = codex_status_line(&lines, &non_empty, index) {
            tasks = Some(found);
            break;
        }
        if !is_codex_live_bottom_pane_row(line) {
            break;
        }
    }
    // Footer below the composer's bottom border (input lines above it are
    // user-editable and never scanned).
    if tasks.is_none() {
        if let Some(border) = non_empty[composer_pos + 1..]
            .iter()
            .position(|&index| is_horizontal_rule(lines[index]))
        {
            tasks = non_empty[composer_pos + 1 + border + 1..]
                .iter()
                .find_map(|&index| codex_status_line(&lines, &non_empty, index));
        }
    }
    let tasks = tasks.unwrap_or(Tasks::None);
    BackgroundObservation::Visible(tasks.into_option())
}

/// Rows Codex renders inside its live bottom pane between a background
/// status line and the composer: a wrapped `/ps` control, the running-turn
/// indicator, and queued follow-up messages.
fn is_codex_live_bottom_pane_row(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("/ps") || trimmed.starts_with('↳') || line.contains("esc to interrupt")
}

fn codex_status_line(lines: &[&str], non_empty: &[usize], index: usize) -> Option<Tasks> {
    let captures = CODEX_BACKGROUND_TERMINALS.captures(lines[index])?;
    let has_ps_control = captures
        .get(2)
        .is_some_and(|tail| tail.as_str().contains("/ps"));
    if !has_ps_control {
        // Wrapped: the `/ps to view` control must open the next line.
        let next = non_empty.iter().find(|&&candidate| candidate > index)?;
        if !lines[*next].trim_start().starts_with("/ps") {
            return None;
        }
    }
    Some(Tasks::from_digits(captures.get(1)?.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str =
        "───────────────────────────────────────────────────────────────────────────";

    fn claude_screen(above: &str, footer: &str) -> String {
        format!(
            "{above}\n\n{RULE}\n❯ \n{RULE}\n  ● herdr-fork  Opus 5.5 · cursor/workspace-features-9ed8\n  {footer}\n"
        )
    }

    fn claude(screen: &str) -> BackgroundObservation {
        observe_background_tasks(Some(Agent::Claude), screen)
    }

    fn codex(screen: &str) -> BackgroundObservation {
        observe_background_tasks(Some(Agent::Codex), screen)
    }

    use BackgroundObservation::{Hidden, Visible};

    #[test]
    fn claude_footer_with_plural_shells_reports_count() {
        let screen = claude_screen("⏺ Done.", "⏵⏵ auto mode on · 2 shells · ↓ to manage");
        assert_eq!(claude(&screen), Visible(Some(2)));
    }

    #[test]
    fn claude_footer_with_single_shell_reports_one() {
        let screen = claude_screen("⏺ Done.", "⏵⏵ auto mode on · 1 shell · ↓ to manage");
        assert_eq!(claude(&screen), Visible(Some(1)));
        let screen = claude_screen("⏺ Done.", "1 shell · ↓ to manage");
        assert_eq!(claude(&screen), Visible(Some(1)));
    }

    #[test]
    fn claude_footer_without_shells_reports_none() {
        let screen = claude_screen("⏺ Done.", "⏵⏵ auto mode on (shift+tab to cycle)");
        assert_eq!(claude(&screen), Visible(None));
        let screen = claude_screen(
            "⏺ Done.",
            "⏵⏵ auto mode on (shift+tab to cycle) · esc to interrupt",
        );
        assert_eq!(claude(&screen), Visible(None));
    }

    #[test]
    fn claude_old_transcript_count_never_overrides_current_footer() {
        // An older screen's footer scrolled into history (count 3) while the
        // live footer reports 1.
        let screen = format!(
            "{RULE}\n❯ run tests\n{RULE}\n  ⏵⏵ auto mode on · 3 shells · ↓ to manage\n⏺ Ran.\n\n{}",
            claude_screen("⏺ Done.", "⏵⏵ auto mode on · 1 shell · ↓ to manage")
        );
        assert_eq!(claude(&screen), Visible(Some(1)));
    }

    #[test]
    fn claude_finished_tasks_clear_even_with_old_lines_in_history() {
        let screen = format!(
            "  ⏵⏵ auto mode on · 3 shells · ↓ to manage\n✻ Waiting for 2 background agents to finish\n⏺ All done.\n{}",
            claude_screen("⏺ Summary written.", "⏵⏵ auto mode on (shift+tab to cycle)")
        );
        assert_eq!(claude(&screen), Visible(None));
    }

    #[test]
    fn claude_prompt_text_cannot_impersonate_shell_footer() {
        let screen = format!(
            "⏺ Done.\n\n{RULE}\n❯ · 3 shells · please\n{RULE}\n  ⏵⏵ auto mode on (shift+tab to cycle)\n"
        );
        assert_eq!(claude(&screen), Visible(None));
    }

    #[test]
    fn claude_waiting_for_background_agents_is_counted() {
        let screen = claude_screen(
            "⏺ Launched agents.\n\n✻ Waiting for 3 background agents to finish\n  ⎿  Tip: Use /btw to ask a side question",
            "⏵⏵ auto mode on · 1 shell · ↓ to manage",
        );
        assert_eq!(claude(&screen), Visible(Some(4)));
    }

    #[test]
    fn claude_without_live_prompt_box_is_hidden() {
        let transcript = "⏺ Done.\n  ⏵⏵ auto mode on · 2 shells · ↓ to manage\n\n  Showing detailed transcript · ctrl+o to toggle\n";
        assert_eq!(claude(transcript), Hidden);
        let dialog =
            format!("{RULE}\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n\n Esc to cancel\n");
        assert_eq!(claude(&dialog), Hidden);
    }

    #[test]
    fn counts_use_ascii_digits_with_checked_conversion() {
        let screen = claude_screen("⏺", "⏵⏵ auto mode on · 12345 shells · ↓ to manage");
        assert_eq!(claude(&screen), Visible(Some(12345)));
        // Non-ASCII digits are not counts.
        let screen = claude_screen("⏺", "⏵⏵ auto mode on · ٣ shells · ↓ to manage");
        assert_eq!(claude(&screen), Visible(None));
        // Overflow degrades to "running, count unknown".
        let screen = claude_screen("⏺", "⏵⏵ auto mode on · 99999999999 shells · ↓ to manage");
        assert_eq!(claude(&screen), Visible(Some(0)));
        let screen = claude_screen("⏺", "⏵⏵ auto mode on · 0 shells · ↓ to manage");
        assert_eq!(claude(&screen), Visible(None));
    }

    #[test]
    fn codex_background_terminal_status_reports_count() {
        let screen = "• Ran cargo test\n\n  1 background terminal running · /ps to view · /stop to close\n\n› Ask Codex to do anything\n\n  GPT-6.2-Sol medium · ~\\proj\n";
        assert_eq!(codex(screen), Visible(Some(1)));
        let screen = "  3 background terminals running · /ps to view · /stop to close\n› Ask Codex to do anything\n";
        assert_eq!(codex(screen), Visible(Some(3)));
    }

    #[test]
    fn codex_wrapped_status_line_still_counts() {
        let screen = "  2 background terminals running ·\n  /ps to view · /stop to close\n› Ask Codex to do anything\n";
        assert_eq!(codex(screen), Visible(Some(2)));
    }

    #[test]
    fn codex_command_output_without_ps_control_is_ignored() {
        let screen = "• Ran echo\n  └ 3 background terminals running\n    done\n› Ask Codex to do anything\n  GPT-6.2-Sol medium\n";
        assert_eq!(codex(screen), Visible(None));
        let screen = "3 background terminals running\n› Ask Codex to do anything\n";
        assert_eq!(codex(screen), Visible(None));
    }

    #[test]
    fn codex_old_status_line_in_history_never_overrides_current() {
        let screen = "  3 background terminals running · /ps to view · /stop to close\n• Ran a\n• Ran b\n• Ran c\n• Ran d\n• Ran e\n  1 background terminal running · /ps to view · /stop to close\n› Ask Codex to do anything\n";
        assert_eq!(codex(screen), Visible(Some(1)));
        let finished = "  3 background terminals running · /ps to view · /stop to close\n• Ran a\n• Ran b\n• Ran c\n• Ran d\n• Ran e\n› Ask Codex to do anything\n";
        assert_eq!(codex(finished), Visible(None));
    }

    #[test]
    fn codex_status_line_behind_composer_border_and_live_rows_counts() {
        let screen = "  2 background terminals running · /ps to view · /stop to close
───────
› Ask Codex to do anything
───────
  GPT-6.2-Sol medium
";
        assert_eq!(codex(screen), Visible(Some(2)));
        let screen = "  2 background terminals running · /ps to view · /stop to close
• Working (12s • esc to interrupt)
  ↳ queued follow-up
───────
› Ask Codex to do anything
";
        assert_eq!(codex(screen), Visible(Some(2)));
    }

    #[test]
    fn codex_old_status_directly_before_turn_boundary_is_ignored() {
        // Finished turn: the old status line sits right above the completion
        // separator, a summary, or another rule; none of them may be crossed.
        for boundary in [
            "─ Worked for 2m 03s ─────────────",
            "• All tests passed.",
            "───────",
            "■ Conversation interrupted",
        ] {
            let screen = format!(
                "  3 background terminals running · /ps to view · /stop to close
{boundary}
───────
› Ask Codex to do anything
───────
  GPT-6.2-Sol medium
"
            );
            assert_eq!(codex(&screen), Visible(None), "crossed {boundary:?}");
        }
    }

    #[test]
    fn codex_composer_input_is_never_scanned() {
        let screen = "───────
› note:
  3 background terminals running · /ps to view
───────
  GPT-6.2-Sol medium
";
        assert_eq!(codex(screen), Visible(None));
    }

    #[test]
    fn claude_waiting_line_must_end_after_the_phrase() {
        let screen = claude_screen(
            "✻ Waiting for 3 background agents to finish before we continue with the plan",
            "⏵⏵ auto mode on (shift+tab to cycle)",
        );
        assert_eq!(claude(&screen), Visible(None));
    }

    #[test]
    fn codex_idle_footer_reports_none() {
        let screen = "› Ask Codex to do anything\n───────\n  GPT-6.2-Sol medium · ~\\Downloads\\Style Feed Prototype\n  ← for agents · ? for shortcuts                 ⚠ 7 warnings · f2 to view\n";
        assert_eq!(codex(screen), Visible(None));
        let screen = "• No background terminals running.\n› Ask Codex to do anything\n";
        assert_eq!(codex(screen), Visible(None));
    }

    #[test]
    fn codex_without_composer_is_hidden() {
        let screen = "  1 background terminal running · /ps to view · /stop to close\n  Approve command? y/n\n";
        assert_eq!(codex(screen), Hidden);
    }

    #[test]
    fn unsupported_or_missing_agent_reports_none() {
        let screen = claude_screen("⏺", "⏵⏵ auto mode on · 2 shells · ↓ to manage");
        assert_eq!(observe_background_tasks(None, &screen), Visible(None));
        assert_eq!(
            observe_background_tasks(Some(Agent::Pi), &screen),
            Visible(None)
        );
        assert_eq!(
            detect_background_tasks(Some(Agent::Claude), &screen),
            Some(2)
        );
    }
}
