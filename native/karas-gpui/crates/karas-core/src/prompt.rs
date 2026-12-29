//! Live terminal screen prompt parser for OMP, Claude Code, Codex, and Pi running under `herdr-core`.
//!
//! Recognizes:
//! - OMP boxed tool-approval dialogs (`╭─ Allow tool: bash ───╮ ... │ ❯ Approve │ ...`)
//! - Numbered choice prompts (`❯ 1. Yes`, `  2. Yes, allow for session`, `  3. No`)
//! - Multi-select checkbox prompts (`❯ 1. [x] Option A`, `  2. [ ] Option B`, `  Submit`)
//! - Bare cursor-navigated option menus (`❯ Allow once`, `  Deny`)
//! - Strips `<hc>...</hc>` cross-terminal notes before parsing so sibling notes never trigger false prompts.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::Result;
use regex::Regex;

use crate::herdr::HerdrClient;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptOption {
    pub number: String,
    pub label: String,
    pub detail: String,
    pub selected: bool,
    pub checked: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPrompt {
    pub title: String,
    pub question: String,
    pub command: Option<String>,
    pub detail_lines: Vec<String>,
    pub options: Vec<PromptOption>,
    pub submit_label: Option<String>,
    pub hints: Option<String>,
    pub cursor_idx: isize,
    pub bare: bool,
    pub allow_cancel: bool,
    pub space_toggles: bool,
}

impl PendingPrompt {
    /// Returns true if any option carries a multi-select checkbox.
    pub fn is_multi_select(&self) -> bool {
        self.options.iter().any(|o| o.checked.is_some())
    }

    /// Whether it is the same question, wherever the cursor is and whatever is ticked.
    pub fn asks_the_same(&self, other: &Self) -> bool {
        let labels = |p: &Self| p.options.iter().map(|o| o.label.clone()).collect::<Vec<_>>();
        (&self.title, &self.question, &self.command)
            == (&other.title, &other.question, &other.command)
            && labels(self) == labels(other)
    }

    /// Computes exact `herdr-core` `terminal.keys` key batches needed to pick option `opt_idx`.
    /// For numbered single-choice prompts (not `bare` and not multi-select), sends the digit directly;
    /// for bare/OMP cursor menus, moves the cursor with `up`/`down` then sends `enter` (or `space` to toggle).
    pub fn answer_key_batches(&self, opt_idx: usize) -> Vec<Vec<String>> {
        let Some(opt) = self.options.get(opt_idx) else {
            return Vec::new();
        };

        // Direct numeric hotkey for single-choice numbered prompts (Claude Code / Codex).
        if !self.bare && !self.is_multi_select() && !opt.number.is_empty() {
            if opt.number.len() == 1 && opt.number.chars().all(|c| c.is_ascii_digit()) {
                return vec![vec![opt.number.clone()]];
            }
        }

        // Cursor navigation relative to current highlighted row.
        let mut batches: Vec<Vec<String>> = Vec::new();
        let cur = if self.cursor_idx >= 0 {
            self.cursor_idx as usize
        } else {
            0
        };
        if opt_idx > cur {
            batches.push(vec!["down".to_string(); opt_idx - cur]);
        } else if opt_idx < cur {
            batches.push(vec!["up".to_string(); cur - opt_idx]);
        }

        let action_key = if self.is_multi_select() && self.space_toggles {
            "space"
        } else {
            "enter"
        };
        batches.push(vec![action_key.to_string()]);
        batches
    }

    /// Computes `terminal.keys` to trigger the `Submit` row (or Enter when Space toggles).
    pub fn submit_key_batches(&self) -> Vec<Vec<String>> {
        if self.space_toggles && self.submit_label.is_none() {
            return vec![vec!["enter".to_string()]];
        }
        let target = self.options.len();
        let cur = if self.cursor_idx >= 0 {
            self.cursor_idx as usize
        } else {
            0
        };
        let mut batches = Vec::new();
        if target > cur {
            batches.push(vec!["down".to_string(); target - cur]);
        } else if target < cur {
            batches.push(vec!["up".to_string(); cur - target]);
        }
        batches.push(vec!["enter".to_string()]);
        batches
    }

    /// Computes `terminal.keys` to dismiss/cancel the prompt.
    pub fn cancel_key_batches(&self) -> Vec<Vec<String>> {
        vec![vec!["esc".to_string()]]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Option(usize),
    Submit,
    Cancel,
}

/// Answers what the session at `address` asks, if that `is_it`. False if it asks something else by
/// now, or nothing.
pub fn answer_prompt(
    client: &HerdrClient,
    address: &str,
    kind: &str,
    is_it: impl Fn(&PendingPrompt) -> bool,
    answer: Answer,
) -> Result<bool> {
    let screen = client.read_screen(address, 0)?;
    // The cursor may have moved since, so the keys are worked out from what is there.
    let Some(now) = parse_screen_prompt(&screen, kind).filter(is_it) else { return Ok(false) };
    let batches = match answer {
        Answer::Option(at) => now.answer_key_batches(at),
        Answer::Submit => now.submit_key_batches(),
        Answer::Cancel => now.cancel_key_batches(),
    };
    for (at, batch) in batches.iter().enumerate() {
        if at > 0 {
            std::thread::sleep(Duration::from_millis(45));
        }
        let keys: Vec<&str> = batch.iter().map(String::as_str).collect();
        client.send_keys(address, &keys)?;
    }
    Ok(true)
}

static RE_ANSI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])")
        .expect("valid ansi regex")
});
static RE_HC_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<hc(\s[^>]*)?>").expect("valid hc tag regex"));
static RE_OMP_TOP_UNI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[╭┌]─\s*(.*?)\s*─+[╮┐]$").expect("valid omp top uni"));
static RE_OMP_TOP_ASCII: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\+-\s*(.*?)\s*-+\+$").expect("valid omp top ascii"));
static RE_OMP_HINTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\bchoose\b.*\bselect\b|\bdeny and send\b|\bapprove\b.*\bdeny\b|\bapprove\s*·)")
        .expect("valid omp hints")
});
static RE_OMP_CURSOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([❯›→▶➤>])\s+(\S.*)$").expect("valid omp cursor"));
static RE_NUMBERED_OPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([❯›>→▶]\s*)?([↑↓]\s*)?(\d{1,3})[.)]\s+(.+)$").expect("valid numbered opt")
});
static RE_CHECKBOX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[([ xX✓✔☒])\]\s+").expect("valid checkbox"));
static RE_CLOSING_SUBMIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([❯›>→▶]\s*)?(Submit|Next)(?:\s{2,}.*)?$").expect("valid submit"));
static RE_HINT_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:esc\s+to\s+cancel|enter\s+to\s+(?:select|confirm|submit)|space\s+toggle|tab\s+to\s+amend|↑/↓)\b")
        .expect("valid hint line")
});
static RE_SPACE_TOGGLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bspace\b.*\btoggle\b").expect("valid space toggle"));
static RE_ESC_HINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:\besc\b|⎋)").expect("valid esc hint"));

/// Strips ANSI CSI/OSC escape codes from raw screen text.
pub fn strip_ansi(raw: &str) -> String {
    RE_ANSI.replace_all(raw, "").into_owned()
}

fn trim_frame(s: &str) -> &str {
    s.trim_matches(|c: char| matches!(c, '│' | '┃' | '║' | ' ' | '\t' | '\r'))
}

fn is_horizontal_rule(s: &str) -> bool {
    let t = s.trim();
    t.chars().count() >= 4
        && t.chars()
            .all(|c| matches!(c, '─' | '━' | '═' | '╭' | '╮' | '╰' | '╯' | '├' | '┤' | '┌' | '┐' | '└' | '┘' | '-' | '+'))
}

/// Blanks rows covered by `<hc>...</hc>` cross-terminal notes (preserving row count)
/// so another agent's output quoted inside `<hc>` never triggers false prompts.
pub fn blank_hc_notes(lines: &[String]) -> Vec<String> {
    let mut out = lines.to_vec();
    let mut in_note = false;
    for (idx, line) in lines.iter().enumerate() {
        let mut blank = false;
        if in_note {
            if is_horizontal_rule(trim_frame(line)) {
                in_note = false;
            } else {
                blank = true;
                in_note = !line.contains("</hc>");
            }
        } else if let Some(m) = RE_HC_OPEN.find(line) {
            blank = true;
            in_note = !line[m.end()..].contains("</hc>");
        }
        if blank {
            out[idx].clear();
        }
    }
    out
}

/// Parses an active approval or interactive question dialog from a `herdr-core` terminal screen.
/// Returns `None` when the screen has no interactive prompt.
pub fn parse_screen_prompt(raw_screen: &str, blocked_kind: &str) -> Option<PendingPrompt> {
    let clean = strip_ansi(raw_screen).replace("\r\n", "\n");
    let raw_lines: Vec<String> = clean.split('\n').map(str::to_string).collect();
    let lines = blank_hc_notes(&raw_lines);

    // 1. OMP (oh-my-pi) boxed approval dialog (`╭─ Allow tool: ... ───╮ ... ╰───╯`).
    if let Some(p) = parse_omp_approval(&lines) {
        return Some(p);
    }

    // 2. Numbered choice / multi-select prompt (Claude Code, Codex, Pi).
    if let Some(p) = parse_numbered_prompt(&lines, blocked_kind) {
        return Some(p);
    }

    // 3. Bare cursor-selected list (only when herdr-core explicitly marks pane as blocked).
    if !blocked_kind.is_empty()
        && let Some(p) = parse_bare_prompt(&lines, blocked_kind)
    {
        return Some(p);
    }

    None
}

fn is_omp_box_bottom(t: &str) -> Option<bool> {
    if t.chars().count() < 6 {
        return None;
    }
    if (t.starts_with('╰') && t.ends_with('╯')) || (t.starts_with('└') && t.ends_with('┘')) {
        let inner = &t[3..t.len() - 3];
        if inner.chars().all(|c| c == '─') {
            return Some(false);
        }
    }
    if t.starts_with('+') && t.ends_with('+') && t[1..t.len() - 1].chars().all(|c| c == '-') {
        return Some(true);
    }
    None
}

fn is_omp_box_divider(t: &str, ascii: bool) -> bool {
    if t.chars().count() < 6 {
        return false;
    }
    if ascii {
        t.starts_with('+') && t.ends_with('+') && t[1..t.len() - 1].chars().all(|c| c == '-')
    } else {
        t.starts_with('├')
            && t.ends_with('┤')
            && t[3..t.len() - 3].chars().all(|c| c == '─')
    }
}

fn omp_box_inner(line: &str, ascii: bool) -> Option<String> {
    let t = line.trim();
    let v = if ascii { "|" } else { "│" };
    if t.len() < 2 * v.len() || !t.starts_with(v) || !t.ends_with(v) {
        return None;
    }
    let inner = &t[v.len()..t.len() - v.len()];
    Some(inner.trim_matches(' ').to_string())
}

fn omp_box_top_title(line: &str, ascii: bool) -> Option<String> {
    let t = line.trim();
    if t.chars().count() < 6 {
        return None;
    }
    let re = if ascii {
        &*RE_OMP_TOP_ASCII
    } else {
        &*RE_OMP_TOP_UNI
    };
    re.captures(t)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
}

fn parse_omp_approval(lines: &[String]) -> Option<PendingPrompt> {
    let start_scan = lines.len().saturating_sub(45);
    let mut bottom_idx = None;
    let mut ascii = false;
    for i in (start_scan..lines.len()).rev() {
        if let Some(is_ascii) = is_omp_box_bottom(lines[i].trim()) {
            bottom_idx = Some(i);
            ascii = is_ascii;
            break;
        }
    }
    let bottom = bottom_idx?;

    let mut top_idx = None;
    let mut title = String::new();
    for i in (bottom.saturating_sub(36)..bottom).rev() {
        if let Some(t) = omp_box_top_title(&lines[i], ascii) {
            top_idx = Some(i);
            title = t;
            break;
        }
    }
    let top = top_idx?;

    let mut body_rows: Vec<String> = Vec::new();
    let mut hints: Option<String> = None;
    let mut past_divider = false;
    for row in &lines[top + 1..bottom] {
        let trimmed = row.trim();
        if is_omp_box_divider(trimmed, ascii) {
            past_divider = true;
            continue;
        }
        if let Some(inner) = omp_box_inner(row, ascii) {
            if past_divider {
                if !inner.is_empty() {
                    hints = Some(match hints {
                        Some(prev) => format!("{prev} · {inner}"),
                        None => inner,
                    });
                }
            } else {
                body_rows.push(inner);
            }
        }
    }

    // Verify this box is an interactive approval/choice box (has hints or cursor-highlighted option).
    let has_omp_hints = hints
        .as_deref()
        .is_some_and(|h| RE_OMP_HINTS.is_match(h) || RE_HINT_LINE.is_match(h));

    // Locate the contiguous choice rows starting at the cursor row (`❯ ...`).
    let cursor_row_idx = body_rows.iter().position(|r| RE_OMP_CURSOR.is_match(r))?;
    if !has_omp_hints && !title.to_lowercase().contains("allow") && !title.to_lowercase().contains("approve") {
        return None;
    }

    // Scan upward from cursor_row_idx for unselected sibling options that look like choices
    // (short labels without `Command:` / `Path:` / `File:` prefixes), stopping at context rows.
    let is_context_prefix = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.starts_with("command:")
            || lower.starts_with("path:")
            || lower.starts_with("file:")
            || lower.starts_with("cwd:")
            || lower.starts_with("tool:")
            || lower.starts_with("$ ")
    };

    let mut opt_start = cursor_row_idx;
    while opt_start > 0 {
        let prev = body_rows[opt_start - 1].trim();
        if prev.is_empty() || is_context_prefix(prev) || prev.ends_with('?') || prev.ends_with(':') {
            break;
        }
        // Only treat compact sibling lines as preceding options when title is a known choice box.
        if prev.len() <= 60 {
            opt_start -= 1;
        } else {
            break;
        }
    }

    let mut options = Vec::new();
    let mut cursor_idx: isize = -1;
    for (idx, raw) in body_rows[opt_start..].iter().enumerate() {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        let (selected, label) = if let Some(cap) = RE_OMP_CURSOR.captures(t) {
            (true, cap[2].trim().to_string())
        } else {
            (false, t.to_string())
        };
        if selected {
            cursor_idx = options.len() as isize;
        }
        options.push(PromptOption {
            number: (idx + 1).to_string(),
            label,
            detail: String::new(),
            selected,
            checked: None,
        });
    }

    if options.len() < 2 {
        return None;
    }

    let mut command = None;
    let mut detail_lines = Vec::new();
    for line in &body_rows[..opt_start] {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("Command:").or_else(|| t.strip_prefix("command:")) {
            command = Some(rest.trim().to_string());
        } else if let Some(rest) = t.strip_prefix("$ ") {
            command = Some(rest.trim().to_string());
        } else {
            detail_lines.push(t.to_string());
        }
    }

    let allow_cancel = hints
        .as_deref()
        .is_none_or(|h| RE_ESC_HINT.is_match(h) || h.to_ascii_lowercase().contains("deny"));

    Some(PendingPrompt {
        title: if title.is_empty() {
            "Approval Required".to_string()
        } else {
            title
        },
        question: if let Some(first) = detail_lines.first()
            && first.ends_with('?')
        {
            first.clone()
        } else {
            "Do you want to proceed?".to_string()
        },
        command,
        detail_lines,
        options,
        submit_label: None,
        hints,
        cursor_idx,
        bare: true,
        allow_cancel,
        space_toggles: false,
    })
}

fn parse_numbered_prompt(lines: &[String], blocked_kind: &str) -> Option<PendingPrompt> {
    let offset = lines.len().saturating_sub(42);
    let tail = &lines[offset..];
    let trimmed: Vec<String> = tail.iter().map(|l| trim_frame(l).to_string()).collect();

    let mut best_start = 0usize;
    let mut best_end = 0usize;
    let mut best_opts: Vec<PromptOption> = Vec::new();
    let mut best_submit: Option<(String, bool)> = None;

    let mut cur_start = 0usize;
    let mut cur_last_row = 0usize;
    let mut cur_base = 1usize;
    let mut cur_opts: Vec<PromptOption> = Vec::new();
    let mut cur_submit: Option<(String, bool)> = None;
    for (i, line) in trimmed.iter().enumerate() {
        if let Some(cap) = RE_CLOSING_SUBMIT.captures(line)
            && !cur_opts.is_empty()
            && cur_opts.iter().any(|o| o.checked.is_some())
        {
            cur_submit = Some((cap[2].to_string(), cap.get(1).is_some()));
            if cur_opts.len() >= 2 {
                best_start = cur_start;
                best_end = i;
                best_opts = cur_opts.clone();
                best_submit = cur_submit.clone();
            }
            continue;
        }

        if let Some(cap) = RE_NUMBERED_OPT.captures(line) {
            let num_str = &cap[3];
            let num: usize = num_str.parse().unwrap_or(0);
            let has_up = cap.get(2).is_some_and(|m| m.as_str().starts_with('↑'));
            if num == 1 || (has_up && num > 0) {
                cur_opts.clear();
                cur_submit = None;
                cur_start = i;
                cur_base = num;
            } else if num != cur_base + cur_opts.len() {
                cur_opts.clear();
                cur_submit = None;
                cur_base = 1;
                continue;
            }
            let selected = cap.get(1).is_some();
            let mut label = cap[4].trim().to_string();
            let mut checked = None;
            if let Some(box_cap) = RE_CHECKBOX.captures(&label) {
                let mark = &box_cap[1];
                checked = Some(mark != " ");
                label = label[box_cap[0].len()..].trim().to_string();
            }
            cur_opts.push(PromptOption {
                number: num_str.to_string(),
                label,
                detail: String::new(),
                selected,
                checked,
            });
            cur_last_row = i;
            if cur_opts.len() >= 2 {
                best_start = cur_start;
                best_end = i;
                best_opts = cur_opts.clone();
                best_submit = cur_submit.clone();
            }
        } else if !cur_opts.is_empty()
            && i <= cur_last_row + 1
            && !line.is_empty()
            && !is_horizontal_rule(line)
            && !RE_HINT_LINE.is_match(line)
            && tail[i].starts_with("   ")
        {
            // Indented description row directly below a choice (Claude Code AskUserQuestion style).
            if let Some(last) = cur_opts.last_mut() {
                if !last.detail.is_empty() {
                    last.detail.push(' ');
                }
                last.detail.push_str(line);
                cur_last_row = i;
                if cur_opts.len() >= 2 {
                    best_opts = cur_opts.clone();
                    best_end = i;
                }
            }
        }
    }

    if best_opts.len() < 2 {
        return None;
    }

    // Guard against matching ordinary numbered lists in assistant markdown output:
    // require either a cursor glyph (`❯`/`›`/`>`), checkboxes, a prompt hint line below, or `blocked_kind`.
    let has_cursor = best_opts.iter().any(|o| o.selected)
        || best_submit.as_ref().is_some_and(|(_, sel)| *sel);
    let has_boxes = best_opts.iter().any(|o| o.checked.is_some());
    let hints = trimmed[best_end + 1..]
        .iter()
        .find(|l| RE_HINT_LINE.is_match(l))
        .cloned();
    if !has_cursor && !has_boxes && hints.is_none() && blocked_kind.is_empty() {
        return None;
    }

    // Locate the question line directly above the options.
    let mut question = String::new();
    let mut q_idx = best_start;
    for k in (0..best_start).rev() {
        let l = trimmed[k].trim();
        if !l.is_empty() && !is_horizontal_rule(l) {
            question = l.to_string();
            q_idx = k;
            break;
        }
    }

    // Scan up to 14 rows above `q_idx` for command preview and context title.
    let mut title = String::new();
    let mut command = None;
    let mut detail_lines = Vec::new();
    let ctx_start = q_idx.saturating_sub(14);
    for l in &trimmed[ctx_start..q_idx] {
        let t = l.trim();
        if t.is_empty() || is_horizontal_rule(t) {
            continue;
        }
        if title.is_empty()
            && (t.starts_with("Bash")
                || t.starts_with("Edit")
                || t.starts_with("Write")
                || t.starts_with("Tool")
                || t.starts_with("Allow")
                || t.ends_with("command"))
        {
            title = t.to_string();
        } else if command.is_none()
            && (t.starts_with("$ ")
                || t.starts_with("git ")
                || t.starts_with("rm ")
                || t.starts_with("cargo ")
                || t.starts_with("npm ")
                || t.starts_with("pnpm ")
                || t.starts_with("curl ")
                || t.contains(" && "))
        {
            command = Some(t.strip_prefix("$ ").unwrap_or(t).to_string());
        } else {
            detail_lines.push(t.to_string());
        }
    }

    if title.is_empty() {
        title = if blocked_kind.eq_ignore_ascii_case("approval") || command.is_some() {
            "Approval Required".to_string()
        } else {
            "Agent Question".to_string()
        };
    }

    let cursor_idx = if best_submit.as_ref().is_some_and(|(_, sel)| *sel) {
        best_opts.len() as isize
    } else {
        best_opts
            .iter()
            .position(|o| o.selected)
            .map(|i| i as isize)
            .unwrap_or(0)
    };
    let allow_cancel = hints
        .as_deref()
        .is_none_or(|h| RE_ESC_HINT.is_match(h));
    let space_toggles = hints
        .as_deref()
        .is_some_and(|h| RE_SPACE_TOGGLE.is_match(h));

    Some(PendingPrompt {
        title,
        question: if question.is_empty() {
            "Choose an option".to_string()
        } else {
            question
        },
        command,
        detail_lines,
        options: best_opts,
        submit_label: best_submit.map(|(lbl, _)| lbl),
        hints,
        cursor_idx,
        bare: false,
        allow_cancel,
        space_toggles,
    })
}

fn parse_bare_prompt(lines: &[String], blocked_kind: &str) -> Option<PendingPrompt> {
    let offset = lines.len().saturating_sub(24);
    let trimmed: Vec<String> = lines[offset..]
        .iter()
        .map(|l| trim_frame(l).to_string())
        .collect();
    let cursor_pos = trimmed.iter().rposition(|l| RE_OMP_CURSOR.is_match(l))?;
    let mut start = cursor_pos;
    while start > 0 && !trimmed[start - 1].is_empty() && !is_horizontal_rule(&trimmed[start - 1]) {
        if trimmed[start - 1].ends_with('?') || trimmed[start - 1].ends_with(':') {
            break;
        }
        start -= 1;
    }
    let mut end = cursor_pos;
    while end + 1 < trimmed.len()
        && !trimmed[end + 1].is_empty()
        && !is_horizontal_rule(&trimmed[end + 1])
        && !RE_HINT_LINE.is_match(&trimmed[end + 1])
    {
        end += 1;
    }
    let mut options = Vec::new();
    let mut cursor_idx = 0isize;
    for (idx, line) in trimmed[start..=end].iter().enumerate() {
        let (selected, label) = if let Some(cap) = RE_OMP_CURSOR.captures(line) {
            (true, cap[2].trim().to_string())
        } else {
            (false, line.trim().to_string())
        };
        if selected {
            cursor_idx = idx as isize;
        }
        options.push(PromptOption {
            number: (idx + 1).to_string(),
            label,
            detail: String::new(),
            selected,
            checked: None,
        });
    }
    // omp shows what was chosen once more, with nothing left to do but to submit it.
    if options.len() < 2 && options[0].label != "Submit" {
        return None;
    }
    let question = (0..start)
        .rev()
        .map(|k| trimmed[k].trim())
        .find(|l| !l.is_empty() && !is_horizontal_rule(l))
        .unwrap_or("Waiting for your response")
        .to_string();
    let hints = trimmed[end + 1..]
        .iter()
        .find(|l| RE_HINT_LINE.is_match(l))
        .cloned();
    Some(PendingPrompt {
        title: if blocked_kind.eq_ignore_ascii_case("approval") {
            "Approval Required".to_string()
        } else {
            "Agent Prompt".to_string()
        },
        question,
        command: None,
        detail_lines: Vec::new(),
        options,
        submit_label: None,
        hints,
        cursor_idx,
        bare: true,
        allow_cancel: true,
        space_toggles: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_hc_notes_prevents_false_positive_prompt_from_child_output() {
        let screen = r#"Working on task...
<hc from="t9">
Do you want to proceed?
❯ 1. Yes
  2. No
Esc to cancel
</hc>
Still thinking cleanly."#;
        assert!(parse_screen_prompt(screen, "").is_none());
    }

    #[test]
    fn parses_omp_boxed_tool_approval_and_computes_cursor_keys() {
        let screen = "\
╭─ Allow tool: bash ─────────────────────────────────────────╮
│ Command: git push origin ar/herdr-approval-prompt-panel    │
│ ❯ Approve                                                  │
│   Approve bash for this session                            │
│   Deny                                                     │
├────────────────────────────────────────────────────────────┤
│ ↑/↓ choose · ⏎ select · ⌃⏎/⌃Q approve · ⎋ deny · ⌃O details│
╰────────────────────────────────────────────────────────────╯";
        let p = parse_screen_prompt(screen, "approval").expect("should parse OMP approval");
        assert_eq!(p.title, "Allow tool: bash");
        assert_eq!(
            p.command.as_deref(),
            Some("git push origin ar/herdr-approval-prompt-panel")
        );
        assert_eq!(p.options.len(), 3);
        assert!(p.options[0].selected);
        assert_eq!(p.options[1].label, "Approve bash for this session");
        assert_eq!(p.options[2].label, "Deny");
        assert!(p.allow_cancel);

        // Selecting option 0 (already under cursor) -> just ["enter"].
        assert_eq!(p.answer_key_batches(0), vec![vec!["enter".to_string()]]);
        // Selecting option 2 -> 2x "down", then "enter".
        assert_eq!(
            p.answer_key_batches(2),
            vec![
                vec!["down".to_string(), "down".to_string()],
                vec!["enter".to_string()]
            ]
        );
    }

    #[test]
    fn the_last_step_of_an_omp_question_can_be_submitted() {
        let screen = "\
╭─ Ask ───────────────────────────────────────────╮
│ ✓ Should dependencies be upgraded?              │
│    Minor only   ✓ Major too                     │
│                                                 │
│ ❯ Submit                                        │
│                                                 │
╰─────────────────────────────────────────────────╯";
        let p = parse_screen_prompt(screen, "question").expect("should parse the last step");
        assert_eq!(p.question, "Minor only   ✓ Major too");
        assert_eq!(p.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Submit"]);
        assert_eq!(p.answer_key_batches(0), [["enter".to_string()]]);
        assert!(parse_screen_prompt("❯ hello", "question").is_none());
    }

    #[test]
    fn parses_claude_numbered_approval_prompt_with_command_and_direct_digit_key() {
        let screen = "\
\x1b[1mBash command\x1b[0m
  $ cargo test --workspace
Do you want to proceed?
❯ 1. Yes
  2. Yes, and don't ask again for cargo commands
  3. No
Esc to cancel · Tab to amend";
        let p = parse_screen_prompt(screen, "approval").expect("should parse Claude prompt");
        assert_eq!(p.title, "Bash command");
        assert_eq!(p.command.as_deref(), Some("cargo test --workspace"));
        assert_eq!(p.question, "Do you want to proceed?");
        assert_eq!(p.options.len(), 3);
        assert_eq!(p.answer_key_batches(1), vec![vec!["2".to_string()]]);
        assert_eq!(p.cancel_key_batches(), vec![vec!["esc".to_string()]]);
    }

    #[test]
    fn parses_multi_select_checkbox_prompt_with_space_toggle_and_submit() {
        let screen = "\
Which targets should we benchmark?
❯ 1. [x] macOS arm64 Metal
     Apple Silicon native renderer
  2. [ ] Linux Vulkan
  3. [ ] Windows DX12
  Submit
space Toggle · enter Submit · esc Cancel";
        let p = parse_screen_prompt(screen, "question").expect("should parse multi-select");
        assert!(p.is_multi_select());
        assert!(p.space_toggles);
        assert_eq!(p.options.len(), 3);
        assert_eq!(p.options[0].checked, Some(true));
        assert_eq!(p.options[0].detail, "Apple Silicon native renderer");
        assert_eq!(p.options[1].checked, Some(false));
        assert_eq!(p.submit_label.as_deref(), Some("Submit"));
        assert_eq!(
            p.answer_key_batches(1),
            vec![vec!["down".to_string()], vec!["space".to_string()]]
        );
        assert_eq!(
            p.submit_key_batches(),
            vec![
                vec!["down".to_string(), "down".to_string(), "down".to_string()],
                vec!["enter".to_string()]
            ]
        );
    }

    #[test]
    fn ignores_plain_markdown_numbered_list_without_cursor_or_hints() {
        let screen = "\
Here are the 3 steps I completed:
1. Built karas-core
2. Verified tests
3. Captured screenshots";
        assert!(parse_screen_prompt(screen, "").is_none());
    }
}
