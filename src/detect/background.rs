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

/// The complete current running-turn line: optional bullet, a label, then
/// the live elapsed timer `(…s[ • … to interrupt])` with an optional `· …`
/// suffix, ending the line (same shape as the built-in working fallback).
static CODEX_LIVE_TIMER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:[•◦][ \t]+)?[^\s›•◦■✗✓─▸][^\r\n]* \((?:[0-9]+[hm] )*[0-9]+s(?: • [^\r\n]+? to interrupt)?\)(?: · [^\r\n]*)?[ \t]*$",
    )
    .expect("valid regex")
});

/// Queue headers Codex renders inside the running-turn block.
static CODEX_QUEUE_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^•[ \t]+(?:Queued\s+follow-up\s+inputs|Messages\s+to\s+be\s+submitted\s+(?:after\s+next\s+tool\s+call|at\s+end\s+of\s+turn))",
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
/// Bottom-pane rows above the composer (running-turn block included).
const CODEX_STATUS_ROWS_ABOVE: usize = 12;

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
    // The live composer starts at the bottom-most column-0 `›` line. Codex
    // indents every continuation of the input, so typed text can never
    // produce a column-0 `›` or a column-0 border.
    let Some(composer_pos) = non_empty
        .iter()
        .rev()
        .take(CODEX_COMPOSER_SCAN_LINES)
        .position(|&i| lines[i].starts_with('›'))
        .map(|from_bottom| non_empty.len() - 1 - from_bottom)
    else {
        return BackgroundObservation::Hidden;
    };

    let tasks = codex_status_above_composer(&lines, &non_empty, composer_pos)
        .or_else(|| codex_status_in_footer(&lines, &non_empty, composer_pos))
        .unwrap_or(Tasks::None);
    BackgroundObservation::Visible(tasks.into_option())
}

/// Codex composer borders are full-width rules drawn from column 0.
fn is_codex_border(line: &str) -> bool {
    line.starts_with(['─', '━']) && is_horizontal_rule(line)
}

/// Bottom-pane rows above the composer, nearest first. Crossable: the
/// composer's own top border, a wrapped `/ps` control directly under its
/// status line, and the *current* running-turn block, i.e. a line with the
/// complete live timer shape together with the continuation rows it owns
/// (indented tips such as `└ Tip: …`, queued `↳` inputs and queue headers).
/// Continuation rows only count once that timer line is found above them.
/// Anything else (a reply such as `• Use esc to interrupt …`, a transcript
/// entry, `─ Worked for …`, `▸ Worked for …`, a second rule) is the latest
/// turn boundary: the scan stops, so older status lines are never read.
fn codex_status_above_composer(
    lines: &[&str],
    non_empty: &[usize],
    composer_pos: usize,
) -> Option<Tasks> {
    let mut above = non_empty[..composer_pos].iter().rev().copied().peekable();
    if above
        .peek()
        .is_some_and(|&index| is_codex_border(lines[index]))
    {
        above.next();
    }
    let mut unowned_continuations = false;
    let mut seen_timer = false;
    for index in above.take(CODEX_STATUS_ROWS_ABOVE) {
        let line = lines[index];
        if let Some(found) = codex_status_line(lines, non_empty, index) {
            return (!unowned_continuations).then_some(found);
        }
        if line.trim_start().starts_with("/ps") {
            // Only a wrapped control directly under its status line; the
            // status line itself is checked on the next row.
            let above_index = non_empty
                .iter()
                .rev()
                .find(|&&candidate| candidate < index)?;
            return codex_status_line(lines, non_empty, *above_index)
                .filter(|_| !unowned_continuations);
        }
        if seen_timer {
            // Above the current timer only the status line may follow.
            return None;
        }
        if CODEX_LIVE_TIMER.is_match(line) {
            seen_timer = true;
            unowned_continuations = false;
            continue;
        }
        if is_codex_timer_continuation(line) {
            unowned_continuations = true;
            continue;
        }
        return None;
    }
    None
}

/// Footer rows below the composer's bottom border. The rows between the
/// composer start and that border are the editable input and never read.
fn codex_status_in_footer(
    lines: &[&str],
    non_empty: &[usize],
    composer_pos: usize,
) -> Option<Tasks> {
    let border = non_empty[composer_pos + 1..]
        .iter()
        .position(|&index| is_codex_border(lines[index]))?;
    non_empty[composer_pos + 1 + border + 1..]
        .iter()
        .find_map(|&index| codex_status_line(lines, non_empty, index))
}

/// Rows the live running-turn block may own below its timer line, mirroring
/// Codex's working-status rendering: indented tips/continuations (not a
/// `─`/`▸` completion marker), queued `↳` inputs and the queue headers.
fn is_codex_timer_continuation(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('↳') {
        return true;
    }
    if line.starts_with([' ', '\t']) {
        return !trimmed.starts_with(['─', '▸', '•', '◦', '■', '✗', '✓', '›']);
    }
    CODEX_QUEUE_HEADER.is_match(line)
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

    const CODEX_COMPOSER: &str =
        "───────\n› Ask Codex to do anything\n───────\n  GPT-6.2-Sol medium · ~/proj\n";

    #[test]
    fn codex_status_around_live_timer_block_with_tip_counts() {
        // Status directly above the running timer whose tip continuation sits
        // between the timer and the composer border.
        let screen = format!(
            "  2 background terminals running · /ps to view · /stop to close\n• Working (1m 05s • esc to interrupt)\n  └ Tip: Use /hooks to run commands on lifecycle events\n{CODEX_COMPOSER}"
        );
        assert_eq!(codex(&screen), Visible(Some(2)));
        // Status below the timer block, closest to the composer.
        let screen = format!(
            "• Working (5s • esc to interrupt)\n  └ Tip: Use /hooks to run commands\n  2 background terminals running · /ps to view · /stop to close\n{CODEX_COMPOSER}"
        );
        assert_eq!(codex(&screen), Visible(Some(2)));
        // Queue header and queued inputs owned by the timer.
        let screen = format!(
            "  1 background terminal running · /ps to view · /stop to close\n◦ Exploring (12s) · 3 files\n• Queued follow-up inputs\n  ↳ also update the docs\n{CODEX_COMPOSER}"
        );
        assert_eq!(codex(&screen), Visible(Some(1)));
    }

    #[test]
    fn codex_continuation_rows_without_current_timer_stop_the_scan() {
        // Indented rows not owned by a live timer belong to older output.
        let screen = format!(
            "  3 background terminals running · /ps to view · /stop to close\n  └ Tip: Use /hooks to run commands\n{CODEX_COMPOSER}"
        );
        assert_eq!(codex(&screen), Visible(None));
        // A reply that merely mentions the interrupt key is not a live timer.
        let screen = format!(
            "  3 background terminals running · /ps to view · /stop to close\n• Use esc to interrupt when appropriate.\n{CODEX_COMPOSER}"
        );
        assert_eq!(codex(&screen), Visible(None));
        // A finished turn's timer marker is a boundary, not a live timer.
        let screen = format!(
            "  3 background terminals running · /ps to view · /stop to close\n▸ Worked for 2m 03s\n{CODEX_COMPOSER}"
        );
        assert_eq!(codex(&screen), Visible(None));
        // Only the status line may sit above the current timer.
        let screen = format!(
            "  3 background terminals running · /ps to view · /stop to close\n• Ran cargo test\n• Working (5s • esc to interrupt)\n{CODEX_COMPOSER}"
        );
        assert_eq!(codex(&screen), Visible(None));
    }

    #[test]
    fn codex_editable_input_is_never_read() {
        // A typed rule inside the input is indented, so it is not the bottom
        // border; the status-shaped text after it stays unread.
        let screen = "───────\n› first line\n  ───────\n  2 background terminals running · /ps to view · /stop to close\n───────\n  GPT-6.2-Sol medium\n";
        assert_eq!(codex(screen), Visible(None));
        // A typed `›` is indented and cannot move the composer start.
        let screen = "───────\n› line one\n  3 background terminals running · /ps to view · /stop to close\n  › fake prompt\n───────\n  GPT-6.2-Sol medium\n";
        assert_eq!(codex(screen), Visible(None));
        // The genuine footer below the real bottom border is still read.
        let screen = "───────\n› first line\n  ───────\n───────\n  1 background terminal running · /ps to view · /stop to close\n";
        assert_eq!(codex(screen), Visible(Some(1)));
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
