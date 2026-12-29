//! What an agent did between two messages, the way a terminal would show it: a line for each step,
//! and under it, along a thin rule, what the step changed or printed.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use chrono::DateTime;
use gpui::{
    AnimationExt, AnyElement, CursorStyle, Div, HighlightStyle, Hsla, SharedString, SpringAnimation,
    StyledText, div, prelude::*, px, relative,
};
use karas_core::config::ExpandConfig;
use karas_core::i18n::{Lang, tr};
use karas_core::transcript::{
    ChatItem, ChatItemKind, Command, CommandState, Commands, Subagent, SubagentState, ToolCall, ToolKind,
};
use parking_lot::Mutex;
use serde_json::Value;

use crate::chat_selection::{SelectableText, selectable_plain_text};
use crate::chat_view::{OpenState, resolve_open};
use crate::components::svg_icon;
use crate::files_panel::{
    CodeRow, RowKind, code_rows, counts, edited_files, highlight_rows, render_code_row,
};
use crate::mark::Key;
use crate::markdown::{MONO_FONT, highlight_code_syntect_cached};
use crate::motion::{HDS_SPRING, Reveal, rise_in, rotating_chevron, spinning_svg};
use crate::theme::{KarasTheme, with_alpha};

/// How many lines of an output or a script show before the rest is asked for.
const OUTPUT_LINES: usize = 6;
const COMMAND_LINES: usize = 3;
const DIFF_LINES: usize = 24;
/// Longer lines are cut until everything is asked for.
const LINE_CHARS: usize = 400;
/// A command longer than this is shown by what it is for.
const COMMAND_CHARS: usize = 100;
/// Longer than any row is wide; the row itself cuts it off with an ellipsis.
const SUMMARY_MAX_CHARS: usize = 200;
/// How many steps show at least when there are too many, and in what portions the others go.
const STEPS_SHOWN: usize = 30;
const STEPS_PORTION: usize = 10;
/// A step this young comes in moving.
const FRESH_MS: i64 = 2000;
const MAX_CACHED_DIFFS: usize = 2048;

/// How long something took, to the tenth of a second while that matters.
fn format_duration(ms: i64) -> String {
    let secs = ms / 1000;
    match secs {
        0..60 => format!("{}.{}s", secs, ms % 1000 / 100),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

/// The time a call took or, in a `live` session, has been running. Always for commands, for other
/// calls once it is noticeable.
fn tool_elapsed(tc: &ToolCall, live: bool, now_ms: i64) -> Option<String> {
    if !tc.done && !live {
        return None;
    }
    let ms = tc.elapsed_ms(now_ms)?;
    (tc.kind() == ToolKind::Bash || ms >= 1000).then(|| format_duration(ms))
}

fn input_str<'a>(tc: &'a ToolCall, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| tc.input.get(k)?.as_str().map(str::trim).filter(|s| !s.is_empty()))
}

/// What a call is about, in words short enough for one line.
pub(crate) fn clean_tool_summary(tc: &ToolCall) -> String {
    let name = tc.name.trim();
    // What the agent said the call is for beats anything read off the call itself.
    if let Some(intent) = input_str(tc, &["i", "description", "title"]) {
        return intent.chars().take(SUMMARY_MAX_CHARS).collect();
    }
    if let Some(path) = input_str(tc, &["path", "file_path"]) {
        let short = path.rsplit('/').next().unwrap_or(path);
        return if name.is_empty() {
            short.to_string()
        } else {
            format!("{name} · {short}")
        };
    }
    let raw = tc.summary.trim();
    if raw.is_empty() {
        return name.to_string();
    }
    let mut s = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && *l != "set -e" && *l != "set -euo pipefail")
        .unwrap_or(raw)
        .trim();
    if s.starts_with("PID=")
        || s.starts_with("WID=")
        || s.contains("CGWindowList")
        || s.contains("osascript -e")
    {
        return if name.is_empty() {
            "shell command".to_string()
        } else {
            format!("{name} command")
        };
    }
    // Strip flattened leading shell boilerplate (`set -e`, `set -euo pipefail`, `VAR=val `).
    loop {
        let before = s;
        for prefix in ["set -e ", "set -euo pipefail ", "set -o pipefail "] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim_start();
            }
        }
        if let Some((tok, rest)) = s.split_once(char::is_whitespace)
            && let Some((k, v)) = tok.split_once('=')
            && !k.is_empty()
            && !v.starts_with("$(")
            && k.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            let next = rest.trim_start();
            if !next.is_empty() {
                s = next;
            }
        }
        if s == before {
            break;
        }
    }
    s.chars().take(SUMMARY_MAX_CHARS).collect()
}

/// The icon of a call and what it does, in a word.
fn tool_verb(tc: &ToolCall, lang: Lang) -> (&'static str, SharedString) {
    let (icon, en, zh) = match tc.name.to_ascii_lowercase().as_str() {
        "webfetch" => ("icons/globe.svg", "Read", "读取"),
        "websearch" | "web_search" => ("icons/globe.svg", "Search", "搜索"),
        "grep" | "glob" | "find" | "search" => ("icons/search.svg", "Search", "搜索"),
        "write" => ("icons/pencil.svg", "Write", "写入"),
        "task" | "agent" => ("icons/bot.svg", "Delegate", "委派"),
        "todo" | "todowrite" | "todo_write" | "update_plan" | "update_steps" => {
            ("icons/check-circle.svg", "Tasks", "任务")
        }
        _ => match tc.kind() {
            ToolKind::Read => ("icons/file-text.svg", "Read", "读取"),
            ToolKind::Edit => ("icons/pencil.svg", "Edit", "编辑"),
            ToolKind::Bash => ("icons/terminal.svg", "Run", "运行"),
            ToolKind::Other => return ("icons/wrench.svg", tc.name.clone().into()),
        },
    };
    (icon, tr(lang, en, zh).into())
}

/// The path as seen from the session's folder.
fn shown_path<'a>(path: &'a str, cwd: &str) -> &'a str {
    path.strip_prefix(cwd.trim_end_matches('/'))
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|rest| !cwd.is_empty() && !rest.is_empty())
        .unwrap_or(path)
}

/// The name of a file read, without the lines that were asked for.
fn file_name(path: &str) -> &str {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    name.split(':').next().filter(|n| !n.is_empty()).unwrap_or(name)
}

/// A command as written, and whether the row has room for all of it.
fn command_of(tc: &ToolCall) -> Option<(&str, bool)> {
    let command = input_str(tc, &["command", "cmd", "code"])?;
    let fits = !command.contains('\n') && command.chars().count() <= COMMAND_CHARS;
    Some((command, fits))
}

/// What a call worked on, and whether that is code rather than words.
fn tool_object(tc: &ToolCall, cwd: &str) -> (String, bool) {
    let object = match tc.kind() {
        ToolKind::Bash => command_of(tc).filter(|(_, fits)| *fits).map(|(c, _)| c.to_string()),
        ToolKind::Edit => {
            let files = edited_files(tc);
            match files.as_slice() {
                [] => None,
                [one] => Some(shown_path(one, cwd).to_string()),
                several => Some(several.iter().map(|f| file_name(f)).collect::<Vec<_>>().join(", ")),
            }
        }
        ToolKind::Read => input_str(tc, &["pattern", "query", "url", "file_path", "path"])
            .map(|s| shown_path(s, cwd).to_string()),
        ToolKind::Other => None,
    };
    if let Some(object) = object {
        return (object.chars().take(SUMMARY_MAX_CHARS).collect(), true);
    }
    let summary = clean_tool_summary(tc);
    let words = if summary == tc.name {
        String::new()
    } else {
        // The verb already says the tool's name.
        summary
            .strip_prefix(tc.name.as_str())
            .and_then(|rest| rest.strip_prefix(" · "))
            .map_or_else(|| summary.clone(), str::to_string)
    };
    (words, false)
}

/// The output without what the row already says: how long it took and how it ended. With the exit
/// code, if it tells one.
fn trim_output(text: &str) -> (&str, Option<i32>) {
    let code_in = |line: &str| {
        ["exited with code ", "Exit code "]
            .iter()
            .find_map(|m| line.split_once(m)?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok())
    };
    let (mut rest, mut code) = (text.trim_end(), None);
    loop {
        let (before, last) = rest.rsplit_once('\n').unwrap_or(("", rest));
        let ended = last.starts_with("Command exited with code ").then(|| code_in(last)).flatten();
        if ended.is_none() && !last.starts_with("Wall time: ") {
            break;
        }
        code = code.or(ended);
        rest = before.trim_end();
    }
    if code.is_none() {
        code = rest.lines().take(4).find_map(code_in);
    }
    (rest, code)
}

/// Whether a line of output says that something went well or wrong, if it does.
fn line_verdict(line: &str) -> Option<bool> {
    let line = line.trim_start();
    if line.starts_with(['✓', '✔']) {
        return Some(true);
    }
    let bad = ["✗", "✘", "✕", "×", "error:", "error[", "Error:", "fatal:", "FAIL ", "FAILED"];
    bad.iter().any(|b| line.starts_with(b)).then_some(false)
}

// ---------------------------------------------------------------------------
// Changes
// ---------------------------------------------------------------------------

struct Changes {
    rows: Vec<CodeRow>,
    /// They were read off the output, which then need not be shown again.
    is_result: bool,
}

/// By call, whether it is done, and whether the theme is dark. A call's changes are drawn anew with
/// every frame, but parsed and coloured once.
static CHANGES: LazyLock<Mutex<HashMap<(String, bool, bool), Arc<Changes>>>> =
    LazyLock::new(Default::default);

fn changes_of(tc: &ToolCall, dark: bool) -> Option<Arc<Changes>> {
    let from_result = tc.result.as_deref().filter(|r| looks_like_diff(r, tc.kind() == ToolKind::Edit));
    if tc.kind() != ToolKind::Edit && from_result.is_none() {
        return None;
    }
    let key = (tc.id.clone(), tc.done, dark);
    if let Some(hit) = CHANGES.lock().get(&key).cloned() {
        return Some(hit);
    }
    let changes = Arc::new(read_changes(tc, from_result, dark));
    let mut cache = CHANGES.lock();
    if cache.len() >= MAX_CACHED_DIFFS {
        cache.clear();
    }
    cache.insert(key, changes.clone());
    Some(changes)
}

fn read_changes(tc: &ToolCall, from_result: Option<&str>, dark: bool) -> Changes {
    let named = edited_files(tc).first().copied().unwrap_or_default();
    let mut files: Vec<(&str, Vec<CodeRow>)> =
        tc.diffs.iter().map(|d| (d.path.as_str(), parse_changes(&d.text))).collect();
    if files.is_empty() && tc.kind() == ToolKind::Edit {
        files.push((named, changes_in_input(&tc.input)));
    }
    files.retain(|(_, rows)| !rows.is_empty());
    let is_result = files.is_empty() && from_result.is_some();
    if let Some(result) = from_result.filter(|_| is_result) {
        files.push((named, parse_changes(result)));
    }
    let several = files.len() > 1;
    let mut rows = Vec::new();
    for (path, mut part) in files {
        mark_changed_parts(&mut part);
        highlight_rows(&mut part, Path::new(if path.is_empty() { named } else { path }), dark);
        if several {
            rows.push(CodeRow::new(RowKind::Gap, None, path));
        }
        rows.append(&mut part);
    }
    Changes { rows, is_result }
}

fn changes_in_input(input: &Value) -> Vec<CodeRow> {
    let text = |v: &Value, keys: &[&str]| {
        keys.iter().find_map(|k| v.get(k)?.as_str().map(str::to_string))
    };
    let replaced = |v: &Value| {
        let old = text(v, &["old_string", "old_text", "oldText"]);
        let new = text(v, &["new_string", "new_text", "newText"]);
        (old.is_some() || new.is_some())
            .then(|| replaced_rows(&old.unwrap_or_default(), &new.unwrap_or_default()))
    };
    if let Some(rows) = replaced(input) {
        return rows;
    }
    if let Some(edits) = input.get("edits").and_then(Value::as_array) {
        let mut rows = Vec::new();
        for part in edits.iter().filter_map(replaced).filter(|part| !part.is_empty()) {
            push_gap(&mut rows, "");
            rows.extend(part);
        }
        return rows;
    }
    if let Some(patch) = text(input, &["patch"]) {
        return parse_changes(&patch);
    }
    text(input, &["content"]).map_or_else(Vec::new, |c| code_rows(&c, RowKind::Added, usize::MAX))
}

/// One text in place of another, with a line around what differs.
fn replaced_rows(old: &str, new: &str) -> Vec<CodeRow> {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let shortest = old.len().min(new.len());
    let before = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let after = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(shortest - before)
        .take_while(|(a, b)| a == b)
        .count();
    if before == old.len() && before == new.len() {
        return Vec::new();
    }
    let row = |kind: RowKind| move |line: &&str| CodeRow::new(kind, None, line);
    let mut rows = Vec::new();
    rows.extend(old[..before].last().map(row(RowKind::Context)));
    rows.extend(old[before..old.len() - after].iter().map(row(RowKind::Removed)));
    rows.extend(new[before..new.len() - after].iter().map(row(RowKind::Added)));
    rows.extend(old[old.len() - after..].first().map(row(RowKind::Context)));
    rows
}

fn push_gap(rows: &mut Vec<CodeRow>, text: &str) {
    if !text.is_empty() || rows.last().is_some_and(|r| r.kind != RowKind::Gap) {
        rows.push(CodeRow::new(RowKind::Gap, None, text));
    }
}

/// A line of omp's diffs: its sign, its number and `|` before the text.
fn numbered_line(line: &str) -> Option<CodeRow> {
    let kind = match line.as_bytes().first()? {
        b'+' => RowKind::Added,
        b'-' => RowKind::Removed,
        b' ' => RowKind::Context,
        _ => return None,
    };
    let (number, text) = line[1..].split_once('|')?;
    Some(CodeRow::new(kind, Some(number.trim_start().parse().ok()?), text))
}

/// Reads omp's diffs, unified ones, and the patches of Codex.
fn parse_changes(text: &str) -> Vec<CodeRow> {
    let mut rows = Vec::new();
    if text.lines().find(|l| !l.is_empty()).is_some_and(|l| numbered_line(l).is_some()) {
        for line in text.lines() {
            match numbered_line(line) {
                Some(row) => rows.push(row),
                None => push_gap(&mut rows, ""),
            }
        }
    } else {
        let mut next: Option<(usize, usize)> = None;
        let mut lines = text.lines().peekable();
        while let Some(line) = lines.next() {
            if line.starts_with("--- ") && lines.peek().is_some_and(|l| l.starts_with("+++ ")) {
                let path = lines.next().map_or("", |l| l[4..].trim());
                if !rows.is_empty() {
                    push_gap(&mut rows, path.strip_prefix("b/").unwrap_or(path));
                }
                continue;
            }
            let file = ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
                .iter()
                .find_map(|p| line.strip_prefix(p));
            if let Some(path) = file {
                if !rows.is_empty() {
                    push_gap(&mut rows, path);
                }
                next = None;
                continue;
            }
            if line.starts_with("diff --git ") {
                next = None;
                continue;
            }
            if line.starts_with("*** ") || line.starts_with('\\') {
                continue;
            }
            if next.is_none() && (line.starts_with("index ") || line.starts_with("new file mode ")) {
                continue;
            }
            if let Some(rest) = line.strip_prefix("@@") {
                let start = |sign: char| {
                    let (_, after) = rest.split_once(sign)?;
                    after.split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok()
                };
                let numbered = rest.trim_start().starts_with('-');
                next = numbered.then(|| Some((start('-')?, start('+')?))).flatten();
                let context = match numbered {
                    true => rest.split_once("@@").map_or("", |(_, c)| c.trim()),
                    false => rest.trim(),
                };
                if !rows.is_empty() || !context.is_empty() {
                    push_gap(&mut rows, context);
                }
                continue;
            }
            let (kind, text) = match line.as_bytes().first() {
                Some(b'+') => (RowKind::Added, &line[1..]),
                Some(b'-') => (RowKind::Removed, &line[1..]),
                Some(b' ') => (RowKind::Context, &line[1..]),
                _ => (RowKind::Context, line),
            };
            let number = next.map(|(old, new)| if kind == RowKind::Removed { old } else { new });
            if let Some((old, new)) = &mut next {
                *old += usize::from(kind != RowKind::Added);
                *new += usize::from(kind != RowKind::Removed);
            }
            rows.push(CodeRow::new(kind, number, text));
        }
    }
    while rows.last().is_some_and(|r| r.kind == RowKind::Gap) {
        rows.pop();
    }
    rows
}

/// Finds what differs between lines that were replaced one for one.
fn mark_changed_parts(rows: &mut [CodeRow]) {
    let mut at = 0;
    while at < rows.len() {
        let run = |from: usize, kind: RowKind| {
            rows[from..].iter().take_while(|r| r.kind == kind).count()
        };
        let removed = run(at, RowKind::Removed);
        let added = run(at + removed, RowKind::Added);
        if removed > 0 && removed == added {
            for i in at..at + removed {
                if let Some((old, new)) = changed_parts(&rows[i].text, &rows[i + removed].text) {
                    rows[i].changed = old;
                    rows[i + removed].changed = new;
                }
            }
        }
        at += (removed + added).max(1);
    }
}

/// The differing middle of two lines, in whole words. `None` if they have too little in common for
/// that to say anything.
fn changed_parts(old: &str, new: &str) -> Option<(Range<usize>, Range<usize>)> {
    let in_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut before: usize =
        old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
    before = old[..before].trim_end_matches(in_word).len();
    let mut after: usize = old[before..]
        .chars()
        .rev()
        .zip(new[before..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let kept = &old[old.len() - after..];
    after = kept.trim_start_matches(in_word).len();
    let common = old[..before].trim().len() + old[old.len() - after..].trim().len();
    if common * 4 < old.trim().len().min(new.trim().len()) || old == new {
        return None;
    }
    Some((before..old.len() - after, before..new.len() - after))
}

fn looks_like_diff(text: &str, of_edit: bool) -> bool {
    let text = text.trim_start();
    if ["@@", "--- ", "+++ ", "diff --git"].iter().any(|p| text.starts_with(p)) {
        return true;
    }
    if !text.starts_with(['+', '-']) {
        return false;
    }
    let has = |sign: char| text.lines().take(24).any(|l| l.starts_with(sign));
    of_edit || (has('+') && has('-'))
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

enum Step<'a> {
    Thinking(&'a ChatItem, &'a str),
    Tool(&'a ChatItem, &'a ToolCall),
    /// Files read one after the other, in one line.
    Reads(&'a ChatItem, Vec<&'a ToolCall>),
}

fn is_file_read(tc: &ToolCall) -> bool {
    tc.name.eq_ignore_ascii_case("read") && !tc.is_error
}

fn steps_of<'a>(items: &[&'a ChatItem]) -> Vec<Step<'a>> {
    let mut steps: Vec<Step<'a>> = Vec::new();
    for item in items {
        match &item.kind {
            ChatItemKind::Thinking { text } => steps.push(Step::Thinking(item, text)),
            ChatItemKind::Tool(tc) if is_file_read(tc) => match steps.last_mut() {
                Some(Step::Reads(_, reads)) => reads.push(tc),
                _ => steps.push(Step::Reads(item, vec![tc])),
            },
            ChatItemKind::Tool(tc) => steps.push(Step::Tool(item, tc)),
            _ => {}
        }
    }
    steps
}

/// How many of the first steps to leave out. In portions, so what is read doesn't move with every
/// step that comes.
fn hidden_steps(count: usize) -> usize {
    count.saturating_sub(STEPS_SHOWN) / STEPS_PORTION * STEPS_PORTION
}

/// The first line of a thought.
fn thought_title(text: &str) -> String {
    text.lines()
        .map(|l| l.trim().trim_matches(|c| c == '*' || c == '#').trim())
        .find(|l| !l.is_empty())
        .map_or_else(String::new, |title| title.chars().take(SUMMARY_MAX_CHARS).collect())
}

/// A step's line.
struct Line {
    icon: &'static str,
    verb: SharedString,
    object: String,
    code: bool,
    bad: bool,
    running: bool,
    /// What a command is stands out from what it printed.
    strong: bool,
    meta: Vec<Div>,
}

pub(crate) struct Steps<'a> {
    pub key: &'a str,
    pub items: &'a [&'a ChatItem],
    pub cwd: &'a str,
    pub open_state: &'a OpenState,
    pub expand: &'a ExpandConfig,
    /// The session goes on, so what isn't done is running.
    pub live: bool,
    /// When its terminal was started. Subagents from before are gone.
    pub since: i64,
    /// What subagents at work did last, by their names.
    pub agent_steps: &'a HashMap<String, ToolCall>,
    /// How far the shell calls that run are, by their ids.
    pub running: &'a HashMap<String, Commands>,
    /// None may be left out, such as when a search found something among them.
    pub all: bool,
    pub size: f32,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub render_thinking: &'a dyn Fn(&str, &str) -> AnyElement,
    pub on_set_open: Arc<dyn Fn(String, bool) + 'static>,
}

impl Steps<'_> {
    pub fn render(&self) -> AnyElement {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let steps = steps_of(self.items);
        let hidden = if self.all { 0 } else { hidden_steps(steps.len()) };
        let mut list = div().w_full().min_w_0().flex().flex_col();
        if hidden > 0 {
            let key = format!("{}:all", self.key);
            let (open, mounted) = resolve_open(self.open_state, &key, false);
            let label = match (open, self.lang) {
                (true, _) => tr(self.lang, "Only the latest steps", "只看最近几步").to_string(),
                (_, Lang::Zh) => format!("显示前面的 {hidden} 步"),
                _ => format!("Show {hidden} earlier steps"),
            };
            let earlier = mounted.then(|| {
                div()
                    .flex()
                    .flex_col()
                    .children(steps[..hidden].iter().map(|s| self.step(s, now_ms)))
                    .into_any_element()
            });
            list = list
                // In line with what the steps say, past their icons.
                .child(div().pl(px(14.0)).child(self.more_button(key.clone(), label, !open)))
                .child(Reveal::new(SharedString::from(format!("steps-{key}")), open, earlier));
        }
        list.children(steps[hidden..].iter().map(|s| self.step(s, now_ms))).into_any_element()
    }

    fn is_open(&self, key: &str, default: bool) -> (bool, bool) {
        resolve_open(self.open_state, key, default)
    }

    fn step(&self, step: &Step<'_>, now_ms: i64) -> AnyElement {
        let (item, id, drawn) = match step {
            Step::Thinking(item, text) => (item, &item.id, self.thinking(item, text)),
            Step::Tool(item, tc) if !tc.agents.is_empty() => {
                (item, &tc.id, self.delegated(tc, now_ms))
            }
            Step::Tool(item, tc) => (item, &tc.id, self.tool(tc, now_ms)),
            Step::Reads(item, reads) => match reads.as_slice() {
                [one] => (item, &one.id, self.tool(one, now_ms)),
                several => (item, &several[0].id, self.reads(several, now_ms)),
            },
        };
        let fresh = self.live
            && DateTime::parse_from_rfc3339(&item.time)
                .is_ok_and(|t| (0..FRESH_MS).contains(&(now_ms - t.timestamp_millis())));
        let id = SharedString::from(format!("step-in-{id}"));
        if fresh {
            return rise_in(id, 5.0, 280, drawn);
        }
        // Under the same id, or what unfolds in it would start over once it isn't fresh anymore.
        div().id(id).w_full().min_w_0().child(drawn).into_any_element()
    }

    fn thinking(&self, item: &ChatItem, text: &str) -> Div {
        let key = format!("think:{}", item.id);
        let (open, mounted) = self.is_open(&key, self.expand.thinking);
        let line = Line {
            icon: "icons/sparkles.svg",
            verb: tr(self.lang, "Thought", "思考").into(),
            // Unfolded, it starts with the same words.
            object: if open { String::new() } else { thought_title(text) },
            code: false,
            bad: false,
            running: false,
            strong: false,
            meta: Vec::new(),
        };
        let body = mounted.then(|| {
            div().pl(px(8.0)).py(px(2.0)).child((self.render_thinking)(&item.id, text)).into_any_element()
        });
        self.framed("think", &key, line, true, open, body)
    }

    fn reads(&self, reads: &[&ToolCall], now_ms: i64) -> Div {
        let key = format!("{}:reads", reads[0].id);
        // A file that was opened stays in view when the next one is read.
        let touched = reads.iter().any(|tc| self.open_state.contains_key(&tc.id));
        let (open, mounted) = self.is_open(&key, self.expand.read || touched);
        let mut names: Vec<&str> = Vec::new();
        for tc in reads {
            let name = file_name(input_str(tc, &["file_path", "path"]).unwrap_or(&tc.summary));
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        let count = names.len();
        let meta = (count > 1).then(|| {
            self.meta_text(match self.lang {
                Lang::Zh => format!("{count} 个文件"),
                _ => format!("{count} files"),
            })
        });
        let line = Line {
            icon: "icons/file-text.svg",
            verb: tr(self.lang, "Read", "读取").into(),
            object: names.join(", ").chars().take(SUMMARY_MAX_CHARS).collect(),
            code: true,
            bad: false,
            running: self.live && reads.iter().any(|tc| !tc.done),
            strong: false,
            meta: meta.into_iter().collect(),
        };
        let body = mounted.then(|| {
            div()
                .pl(px(8.0))
                .flex()
                .flex_col()
                .children(reads.iter().map(|tc| self.tool(tc, now_ms)))
                .into_any_element()
        });
        self.framed("reads", &key, line, true, open, body)
    }

    fn tool(&self, tc: &ToolCall, now_ms: i64) -> Div {
        let th = self.theme;
        let is_command = tc.kind() == ToolKind::Bash;
        let changes = changes_of(tc, th.dark).filter(|c| !c.rows.is_empty());
        let (output, exit_code) = match tc.result.as_deref() {
            Some(text) if is_command => trim_output(text),
            Some(text) => (text.trim_end(), None),
            None => ("", None),
        };
        let commands = if tc.done { Some(&tc.commands) } else { self.running.get(&tc.id) };
        let commands = commands.filter(|c| is_command && !c.list.is_empty());
        let several = commands.filter(|c| c.list.len() > 1);
        // Each command shows what it printed, if that is known. A call that is over before its
        // commands are, as it went on in the background or was stopped, says so in its result.
        let own_outputs = several.is_some_and(|c| {
            let cut_off = tc.done && c.list.iter().any(|c| c.state == CommandState::Running);
            c.outputs_known
                && !cut_off
                && (output.starts_with("(no output") || c.list.iter().any(|c| c.output.is_some()))
        });
        let output = match commands {
            _ if own_outputs => "",
            Some(running) if !tc.done && several.is_none() => running.list[0].output.as_deref().unwrap_or(""),
            _ => output,
        };
        // An edit's output only repeats what it changed, unless it failed.
        let output = (!output.trim().is_empty()
            && changes.as_ref().is_none_or(|c| tc.is_error && !c.is_result))
        .then_some(output);
        let command = command_of(tc)
            .filter(|(_, fits)| is_command && several.is_none() && !fits)
            .map(|(c, _)| c);

        let (icon, verb) = tool_verb(tc, self.lang);
        let (object, code) = match several {
            Some(commands) => (self.group_title(tc, commands.list.len()), false),
            None => tool_object(tc, self.cwd),
        };
        let mut meta = Vec::new();
        if !tc.is_error && (tc.diff_added > 0 || tc.diff_removed > 0) {
            meta.push(counts(tc.diff_added, tc.diff_removed, th));
        }
        if tc.is_error {
            let label = match (exit_code, self.lang) {
                (Some(code), Lang::Zh) => format!("退出码 {code}"),
                (Some(code), _) => format!("exit {code}"),
                _ => tr(self.lang, "failed", "失败").to_string(),
            };
            meta.push(self.meta_text(label).text_color(th.danger));
        }
        meta.extend(tool_elapsed(tc, self.live, now_ms).map(|t| self.meta_text(t)));
        let line = Line {
            icon,
            verb,
            object,
            code,
            bad: tc.is_error,
            running: self.live && !tc.done,
            strong: is_command,
            meta,
        };

        let has_body =
            changes.is_some() || output.is_some() || command.is_some() || several.is_some();
        let (open, mounted) = self.is_open(&tc.id, self.expand.tool(tc.kind()));
        let body = (has_body && mounted).then(|| {
            let mut body = div().flex().flex_col();
            if let Some(command) = command {
                let text = self.text(&format!("{}:cmd", tc.id), command, false, th.fg_secondary);
                body = body.child(text);
            }
            for (n, command) in several.iter().flat_map(|c| c.list.iter().enumerate()) {
                body = body.child(self.command(tc, n, command, own_outputs, now_ms));
            }
            if let Some(changes) = &changes {
                body = body.child(self.changes(&tc.id, &changes.rows));
            }
            if let Some(output) = output {
                let color = if tc.is_error && !is_command { th.danger } else { th.muted_fg };
                let text = self.text(&format!("{}:out", tc.id), output, is_command, color);
                body = body.child(text.when(command.or(several.map(|_| "")).is_some(), |d| d.mt(px(6.0))));
            }
            body.into_any_element()
        });
        self.framed("tool", &tc.id, line, has_body, open, body)
    }

    /// What several commands are for.
    fn group_title(&self, tc: &ToolCall, count: usize) -> String {
        match (input_str(tc, &["i", "description"]), self.lang) {
            (Some(intent), _) => intent.chars().take(SUMMARY_MAX_CHARS).collect(),
            (_, Lang::Zh) => format!("{count} 条命令"),
            _ => format!("{count} commands"),
        }
    }

    /// One of the commands of a shell call. While they run, the one at work stands out.
    fn command(
        &self,
        tc: &ToolCall,
        n: usize,
        command: &Command,
        shows_output: bool,
        now_ms: i64,
    ) -> Div {
        let th = self.theme;
        let key = format!("{}:{n}", tc.id);
        let running = self.live && !tc.done && command.state == CommandState::Running;
        let sign = match command.state {
            _ if running => spinning_svg("icons/loader.svg", 12.0, th.primary),
            CommandState::Done => svg_icon("icons/check.svg", 12.0, th.muted_fg).into_any_element(),
            CommandState::Failed => svg_icon("icons/x.svg", 12.0, th.danger).into_any_element(),
            _ => div().size(px(4.0)).rounded_full().bg(with_alpha(th.muted_fg, 0.6)).into_any_element(),
        };
        let mut meta = Vec::new();
        if let Some(code) = command.exit_code {
            let label = match self.lang {
                Lang::Zh => format!("退出码 {code}"),
                _ => format!("exit {code}"),
            };
            meta.push(self.meta_text(label).text_color(th.danger));
        }
        let now = if running { tc.started_ms.map(|from| now_ms - from) } else { command.to_ms };
        let took = command.from_ms.zip(now).map(|(from, to)| to - from);
        // One that is over at once has nothing to tell.
        meta.extend(took.filter(|ms| *ms >= 100).map(|ms| self.meta_text(format_duration(ms))));

        let line_height = px(self.size + 7.0);
        let lit = match command.state {
            CommandState::Skipped => 0.5,
            _ if tc.done || running => 1.0,
            _ => 0.5,
        };
        let line = div()
            .key(SharedString::from(format!("command-{key}")))
            .w_full()
            .min_w_0()
            .pl(px(8.0))
            .flex()
            .items_start()
            .child(
                div()
                    .w(px(12.0))
                    .h(line_height)
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(sign),
            )
            .child(self.text(&format!("{key}:cmd"), &command.text, false, th.fg_secondary).min_w_0())
            .child(
                div().h(line_height).pl(px(8.0)).flex_shrink_0().flex().items_center().gap(px(8.0)).children(meta),
            )
            .with_spring(
                SharedString::from(format!("command-lit-{key}")),
                SpringAnimation::new(HDS_SPRING).to(lit),
                |line, lit| line.opacity(lit),
            );
        let output = command.output.as_deref().filter(|_| shows_output).map(|output| {
            let text = self.text(&format!("{key}:out"), output, true, th.muted_fg);
            div().pl(px(20.0)).pb(px(4.0)).child(text).into_any_element()
        });
        let shown = output.is_some();
        div()
            .child(line)
            .child(Reveal::new(SharedString::from(format!("command-out-{key}")), shown, output))
    }

    /// A call that handed work to subagents, and how each of them is doing.
    fn delegated(&self, tc: &ToolCall, now_ms: i64) -> Div {
        let (icon, verb) = tool_verb(tc, self.lang);
        let count = tc.agents.len();
        let object = match (input_str(tc, &["i"]), self.lang) {
            (Some(intent), _) => intent.chars().take(SUMMARY_MAX_CHARS).collect(),
            (_, Lang::Zh) => format!("{count} 个子智能体"),
            _ if count == 1 => "1 subagent".to_string(),
            _ => format!("{count} subagents"),
        };
        let running = tc.agents.iter().filter(|a| a.runs(self.since, now_ms)).count();
        let mut meta = Vec::new();
        if running > 0 && count > 1 {
            meta.push(self.meta_text(format!("{}/{count}", count - running)));
        }
        let line = Line {
            icon,
            verb,
            object,
            code: false,
            bad: tc.is_error,
            running: running > 0,
            strong: false,
            meta,
        };
        let (open, mounted) = self.is_open(&tc.id, true);
        let body = mounted.then(|| {
            let agents = tc.agents.iter().map(|agent| self.subagent(&tc.id, agent, now_ms));
            div().pl(px(8.0)).flex().flex_col().children(agents).into_any_element()
        });
        self.framed("tool", &tc.id, line, true, open, body)
    }

    fn subagent(&self, call: &str, agent: &Subagent, now_ms: i64) -> Div {
        let th = self.theme;
        let running = agent.runs(self.since, now_ms);
        let step = self.agent_steps.get(&agent.id).filter(|_| running);
        let object = step.map_or_else(String::new, |step| {
            let (_, verb) = tool_verb(step, self.lang);
            format!("{verb} {}", tool_object(step, self.cwd).0)
        });
        let bad = agent.state == SubagentState::Failed;
        let mut meta = Vec::new();
        if bad {
            let label = tr(self.lang, "failed", "失败").to_string();
            meta.push(self.meta_text(label).text_color(th.danger));
        } else if !running && agent.state != SubagentState::Done {
            meta.push(self.meta_text(tr(self.lang, "stopped", "已中断").to_string()));
        }
        let until = if running { Some(now_ms) } else { agent.ended_ms };
        let took = agent.started_ms.zip(until).map(|(from, to)| (to - from).max(0));
        meta.extend(took.map(|ms| self.meta_text(format_duration(ms))));
        let line = Line {
            icon: match agent.state {
                SubagentState::Done => "icons/check-circle.svg",
                _ => "icons/bot.svg",
            },
            verb: agent.id.clone().into(),
            object,
            code: false,
            bad,
            running,
            strong: false,
            meta,
        };
        self.framed("agent", &format!("{call}:{}", agent.id), line, false, false, None)
    }

    fn meta_text(&self, text: String) -> Div {
        div()
            .flex_shrink_0()
            .whitespace_nowrap()
            .text_size(px(self.size - 1.0))
            .font_family(MONO_FONT)
            .text_color(self.theme.muted_fg)
            .child(text)
    }

    /// A step's line and, along a rule that starts under its icon, what belongs to it.
    fn framed(
        &self,
        kind: &str,
        key: &str,
        line: Line,
        unfolds: bool,
        open: bool,
        body: Option<AnyElement>,
    ) -> Div {
        let th = self.theme;
        let group = SharedString::from(format!("{kind}-line-{key}"));
        let quiet = if line.bad { th.danger } else { th.muted_fg };
        let lit = move |s: gpui::StyleRefinement| if unfolds { s.text_color(th.fg) } else { s };
        let icon = if line.running {
            spinning_svg("icons/loader.svg", 14.0, th.muted_fg)
        } else {
            svg_icon(line.icon, 14.0, quiet).into_any_element()
        };
        let row = div()
            .key(SharedString::from(format!("{kind}-row-{key}")))
            .group(group.clone())
            // Has the row redrawn when the pointer comes and goes, for what is lit in it.
            .hover(|s| s)
            .max_w_full()
            .min_h(px(self.size + 12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(self.size))
            .line_height(relative(1.45))
            .child(div().size(px(14.0)).flex_shrink_0().child(icon))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(self.size + 0.5))
                    .text_color(quiet)
                    .when(!line.bad, |d| d.group_hover(group.clone(), lit))
                    .child(line.verb),
            )
            .when(!line.object.is_empty(), |d| {
                d.child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .when(line.code, |d| d.font_family(MONO_FONT))
                        .text_color(if line.strong { th.fg } else { th.fg_secondary })
                        .group_hover(group.clone(), lit)
                        .child(line.object),
                )
            })
            .children(line.meta)
            .when(unfolds, |d| {
                let chevron = rotating_chevron(
                    SharedString::from(format!("{kind}-chev-{key}")),
                    open,
                    11.0,
                    th.muted_fg,
                );
                let (key, on_set_open) = (key.to_string(), self.on_set_open.clone());
                d.cursor(CursorStyle::PointingHand)
                    .active(|s| s.opacity(0.74))
                    .on_click(move |_, _, _| on_set_open(key.clone(), !open))
                    .child(
                        div()
                            .flex_shrink_0()
                            .opacity(0.0)
                            .group_hover(group.clone(), |s| s.opacity(0.8))
                            .child(chevron),
                    )
            });
        let body = body.map(|body| {
            div()
                .ml(px(6.5))
                .pl(px(7.0))
                .pb(px(1.0))
                .mb(px(7.0))
                .border_l_1()
                .border_color(th.border)
                .child(body)
                .into_any_element()
        });
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            // Ends before the actions of the message above, which lie over this line.
            .child(div().w_full().pr(px(96.0)).flex().child(row))
            // Also while there is nothing yet, so it unfolds when there is.
            .child(Reveal::new(
                SharedString::from(format!("{kind}-body-{key}")),
                open && body.is_some(),
                body,
            ))
    }

    fn changes(&self, id: &str, rows: &[CodeRow]) -> impl IntoElement {
        let key = format!("{id}:diff");
        let (all, _) = self.is_open(&key, false);
        let hidden = if rows.len() > DIFF_LINES + 1 { rows.len() - DIFF_LINES } else { 0 };
        let shown = if all { rows.len() } else { rows.len() - hidden };
        div()
            .key(SharedString::from(format!("diff-{id}")))
            .flex()
            .flex_col()
            .children(rows[..shown].iter().map(|r| render_code_row(r, self.size, true, self.theme)))
            .when(hidden > 0, |d| d.child(self.more_below(key, hidden, all)))
    }

    fn more_below(&self, key: String, hidden: usize, all: bool) -> AnyElement {
        let label = match (all, self.lang) {
            (true, _) => tr(self.lang, "Show less", "收起").to_string(),
            (_, Lang::Zh) if hidden > 0 => format!("显示剩下的 {hidden} 行"),
            _ if hidden > 0 => format!("Show {hidden} more lines"),
            _ => tr(self.lang, "Show all", "显示全部").to_string(),
        };
        self.more_button(key, label, !all)
    }

    fn more_button(&self, key: String, label: String, open: bool) -> AnyElement {
        let (th, on_set_open) = (self.theme, self.on_set_open.clone());
        div()
            .flex()
            .child(
                div()
                    .key(SharedString::from(format!("more-{key}")))
                    .pl(px(8.0))
                    .py(px(1.0))
                    .text_size(px(self.size - 0.5))
                    .text_color(th.muted_fg)
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.text_color(th.primary))
                    .on_click(move |_, _, _| on_set_open(key.clone(), open))
                    .child(label),
            )
            .into_any_element()
    }

    /// A command or an output: a few lines, and the others when asked for. `from_end` keeps the last.
    fn text(&self, id: &str, text: &str, from_end: bool, color: Hsla) -> Div {
        let th = self.theme;
        let lines: Vec<&str> = text.lines().collect();
        let limit = if id.ends_with(":cmd") { COMMAND_LINES } else { OUTPUT_LINES };
        let hidden = if lines.len() > limit + 1 { lines.len() - limit } else { 0 };
        let few = if from_end { &lines[hidden..] } else { &lines[..lines.len() - hidden] };
        let cut = |line: &str| line.char_indices().nth(LINE_CHARS).map(|(at, _)| at);
        let is_cut = few.iter().any(|l| cut(l).is_some());
        let (all, _) = self.is_open(id, false);

        let mut shown = String::new();
        let mut marks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for line in if all { &lines[..] } else { few } {
            if !shown.is_empty() {
                shown.push('\n');
            }
            let from = shown.len();
            match cut(line).filter(|_| !all) {
                Some(at) => {
                    shown.push_str(&line[..at]);
                    shown.push('…');
                }
                None => shown.push_str(line),
            }
            if let Some(good) = line_verdict(line).filter(|_| !id.ends_with(":cmd")) {
                // What went well only has its tick coloured: there may be many.
                let (color, end) = if good {
                    let tick = line.len() - line.trim_start().len();
                    (th.success, from + tick + '✓'.len_utf8())
                } else {
                    (th.danger, shown.len())
                };
                marks.push((from..end, HighlightStyle::color(color)));
            }
        }
        if id.ends_with(":cmd") {
            // Red is for what went wrong, not for options.
            let calm = |style: &HighlightStyle| style.color.is_none_or(|c| (0.06..0.94).contains(&c.h));
            let colors = highlight_code_syntect_cached(&shown, "bash", th.dark);
            marks.extend(colors.iter().filter(|(_, style)| calm(style)).cloned());
        }
        let key = format!("tool-text-{id}");
        let selectable = if marks.is_empty() {
            selectable_plain_text(key, shown, th)
        } else {
            let shown = SharedString::from(shown);
            let styled = StyledText::new(shown.clone()).with_highlights(marks);
            SelectableText::new(key, shown, styled, th).into_any_element()
        };
        let body = div()
            .pl(px(8.0))
            .min_w_0()
            .text_size(px(self.size))
            .line_height(px(self.size + 7.0))
            .font_family(MONO_FONT)
            .text_color(color)
            .child(selectable);
        let more = (hidden > 0 || is_cut).then_some(());
        if from_end && hidden > 0 {
            let label = match (all, self.lang) {
                (true, _) => tr(self.lang, "Only the last lines", "只看最后几行").to_string(),
                (_, Lang::Zh) => format!("显示前面的 {hidden} 行"),
                _ => format!("Show {hidden} lines above"),
            };
            return div().child(self.more_button(id.to_string(), label, !all)).child(body);
        }
        div().child(body).children(more.map(|()| self.more_below(id.to_string(), hidden, all)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use karas_core::transcript::FileDiff;
    use serde_json::json;

    fn call(name: &str, input: Value, result: &str) -> ToolCall {
        ToolCall {
            id: "t".into(),
            name: name.into(),
            input,
            result: (!result.is_empty()).then(|| result.into()),
            done: true,
            ..Default::default()
        }
    }

    fn rows_of(tc: &ToolCall) -> Vec<(RowKind, Option<usize>, String)> {
        let result = tc.result.as_deref().filter(|r| looks_like_diff(r, tc.kind() == ToolKind::Edit));
        let rows = read_changes(tc, result, true).rows;
        rows.iter().map(|r| (r.kind, r.number, r.text.to_string())).collect()
    }

    use RowKind::{Added, Context, Gap, Removed};

    fn row(kind: RowKind, number: impl Into<Option<usize>>, text: &str) -> (RowKind, Option<usize>, String) {
        (kind, number.into(), text.into())
    }

    #[test]
    fn changes_are_read_from_every_agents_format() {
        let mut omp = call("Edit", json!({ "input": "[a.rs#1A2B]\nPUT 9.=9:\n+b|c" }), "[a.rs#3C4D]\n9:b|c");
        omp.diffs = vec![FileDiff { path: "a.rs".into(), text: "  8|\n -9|x\n-9|a\n+9|b|c\n\n 99|end".into() }];
        assert_eq!(
            rows_of(&omp),
            [
                row(Context, 8, ""),
                row(Gap, None, ""),
                row(Removed, 9, "a"),
                row(Added, 9, "b|c"),
                row(Gap, None, ""),
                row(Context, 99, "end"),
            ]
        );
        omp.diffs = ["a", "b"].map(|p| FileDiff { path: p.into(), text: format!("+1|{p}") }).to_vec();
        assert_eq!(
            rows_of(&omp),
            [row(Gap, None, "a"), row(Added, 1, "a"), row(Gap, None, "b"), row(Added, 1, "b")]
        );

        let claude = call("Edit", json!({ "old_string": "a\nb\nc", "new_string": "a\nx\ny\nc" }), "ok");
        assert_eq!(
            rows_of(&claude),
            [
                row(Context, None, "a"),
                row(Removed, None, "b"),
                row(Added, None, "x"),
                row(Added, None, "y"),
                row(Context, None, "c"),
            ]
        );
        let written = call("Write", json!({ "content": "one\n\n三" }), "ok");
        assert_eq!(rows_of(&written), [row(Added, 1, "one"), row(Added, 2, ""), row(Added, 3, "三")]);

        let patch = "*** Begin Patch\n*** Update File: a.py\n@@ def f():\n-  -- x\n+  y\n*** End Patch";
        assert_eq!(
            rows_of(&call("Edit", json!({ "patch": patch }), "Done")),
            [row(Gap, None, "def f():"), row(Removed, None, "  -- x"), row(Added, None, "  y")]
        );

        let git = "diff --git a/f b/f\nindex 1..2\n--- a/f\n+++ b/f\n@@ -3 +3 @@\n--- old\n+new\n\\ No newline";
        assert_eq!(
            rows_of(&call("Bash", json!({ "command": "git diff" }), git)),
            [row(Removed, 3, "-- old"), row(Added, 3, "new")]
        );
        for output in ["- a\n- list", "+1 555", "plain"] {
            assert!(!looks_like_diff(output, false), "{output}");
        }
    }

    #[test]
    fn what_differs_in_a_line_is_found_in_whole_words() {
        let parts = |old: &str, new: &str| {
            changed_parts(old, new).map(|(a, b)| (old[a].to_string(), new[b].to_string()))
        };
        let found = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(parts("toBe('420px');", "toBe('0');"), found("420px", "0"));
        assert_eq!(parts("let width = 1;", "let widths = 1;"), found("width", "widths"));
        assert_eq!(parts("标题：旧的（一）", "标题：新的（一）"), found("旧的", "新的"));
        assert_eq!(parts("f(a)", "f(a, a)"), found("a", "a, a"));
        assert_eq!(parts("return x;", "let other = 5"), None);
    }

    #[test]
    fn lines_say_what_a_call_worked_on() {
        let object = |name: &str, input: Value| tool_object(&call(name, input, ""), "/w/shop");
        assert_eq!(object("Read", json!({ "file_path": "/w/shop/src/a.rs:1-9" })).0, "src/a.rs:1-9");
        assert_eq!(object("Read", json!({ "file_path": "/w/shopping/a.rs" })).0, "/w/shopping/a.rs");
        assert_eq!(object("Grep", json!({ "pattern": "min-width", "path": "src" })).0, "min-width");
        assert_eq!(object("glob", json!({ "path": "**/*.rs" })).0, "**/*.rs");
        let short = json!({ "command": "pnpm test", "description": "Testing" });
        assert_eq!(object("Bash", short), ("pnpm test".into(), true));
        let long = json!({ "command": "cd x\npnpm test", "description": "Testing" });
        assert_eq!(object("Bash", long), ("Testing".into(), false));
        let two = json!({ "input": "[src/a.rs#1A2B]\nCUT 1.=1\n[b.rs#3C4D]\nCUT 1.=1" });
        assert_eq!(object("Edit", two).0, "a.rs, b.rs");
        assert_eq!(object("mystery", json!({})).0, "");
        assert_eq!(file_name("src/中文.rs:raw"), "中文.rs");
    }

    #[test]
    fn output_ends_without_what_the_line_says() {
        assert_eq!(trim_output("a\nb\n\nWall time: 2.5 seconds\n"), ("a\nb", None));
        assert_eq!(trim_output("a\n\nWall time: 2 seconds\n\nCommand exited with code 101"), ("a", Some(101)));
        assert_eq!(trim_output("Exit code 2\nno such file"), ("Exit code 2\nno such file", Some(2)));
        assert_eq!(trim_output("Command exited with code 1"), ("", Some(1)));
        assert_eq!(trim_output(""), ("", None));
    }

    #[test]
    fn clean_tool_summary_prefers_intent_and_strips_shell_boilerplate() {
        let mut bash = call("bash", json!({ "i": "Building release bundle" }), "");
        bash.summary = "PID=$(pgrep -n -x Karas) WID=$(swift -e ...)".into();
        assert_eq!(clean_tool_summary(&bash), "Building release bundle");
        bash.input = json!({});
        assert_eq!(clean_tool_summary(&bash), "bash command");
        let took = [400, 12_345, 125_000, 3_900_000].map(format_duration);
        assert_eq!(took, ["0.4s", "12.3s", "2m 05s", "1h 05m"]);
    }

    #[test]
    fn many_steps_leave_out_the_first_in_portions() {
        let left_out = [0, 30, 39, 40, 49, 50, 434].map(hidden_steps);
        assert_eq!(left_out, [0, 0, 0, 10, 10, 20, 400]);
    }
}
