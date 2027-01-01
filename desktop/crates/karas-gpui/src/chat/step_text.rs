//! What a step printed, read for what it is: the lines of a file with their numbers, or what a
//! search found and where. Every agent writes these its own way. Whatever doesn't clearly follow
//! one of the ways known here stays as it is.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use gpui::{HighlightStyle, Hsla, SharedString};
use karas_core::transcript::ToolCall;
use parking_lot::Mutex;

use crate::content::chat_selection::{LineNumber, PartLine};
use crate::content::coloring::aside;
use crate::inspector::files_panel::{CodeRow, Marks, RowKind, highlight_rows};
use crate::ui::theme::{KarasTheme, with_alpha};

/// Longer lines are cut until everything is asked for.
const LINE_CHARS: usize = 400;
const MAX_CACHED: usize = 512;
/// How much is coloured before it is first drawn. More would take longer than a frame.
const FIRST_BYTES: usize = 1024;

/// What a call prints, if that is more than words.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Printed<'a> {
    /// A file, from the line `from` if the call says so.
    File { path: Cow<'a, str>, from: Option<usize> },
    /// Lines or files that were found in `path`.
    Found { path: Cow<'a, str>, numbered: bool },
}

impl Printed<'_> {
    fn to_owned(&self) -> Printed<'static> {
        match self {
            Self::File { path, from } => {
                Printed::File { path: path.clone().into_owned().into(), from: *from }
            }
            Self::Found { path, numbered } => {
                Printed::Found { path: path.clone().into_owned().into(), numbered: *numbered }
            }
        }
    }
}

pub fn printed_by(tc: &ToolCall) -> Option<Printed<'_>> {
    let text = |keys: &[&str]| keys.iter().find_map(|k| tc.input.get(k)?.as_str()).unwrap_or_default();
    match tc.name.to_ascii_lowercase().as_str() {
        _ if tc.is_error || !tc.done => None,
        "read" | "view" | "read_file" => {
            let path = text(&["file_path", "path"]);
            // A page is told in words, whatever its address ends with.
            let is_page = path.starts_with("http://") || path.starts_with("https://");
            let from = tc.input.get("offset").and_then(|v| v.as_u64()).map(|n| n.max(1) as usize);
            (!is_page).then(|| Printed::File { path: file_of(path).into(), from })
        }
        "grep" | "search" | "ast_grep" | "glob" | "find" | "ls" => Some(Printed::Found {
            path: file_of(text(&["path"])).into(),
            numbered: tc.input.get("-n").and_then(|v| v.as_bool()) != Some(false),
        }),
        "bash" | "shell" | "exec_command" => printed_by_command(text(&["command", "cmd"])),
        "exec" => printed_by_command(&command_in_script(text(&["input"]))?),
        _ => None,
    }
}

/// The command of a script that only runs it and prints its output, as Codex writes them.
fn command_in_script(script: &str) -> Option<String> {
    let (before, call) = script.split_once("tools.exec_command(")?;
    let (_, after) = call.split_once("cmd")?;
    let value = after.trim_start_matches('"').trim_start().strip_prefix(':')?;
    let mut values = serde_json::Deserializer::from_str(value).into_iter::<String>();
    let command = values.next()?.ok()?;
    let rest: String = value[values.byte_offset()..].split_whitespace().collect();
    let name = before.trim().strip_prefix("const ")?.strip_suffix("= await")?.trim();
    let (_, printed) = rest.split_once("});")?;
    (printed.trim_end_matches(';') == format!("text({name}.output)")).then_some(command)
}

/// What a command prints that does nothing but show a file or search. Codex has no other way to.
pub fn printed_by_command(command: &str) -> Option<Printed<'static>> {
    let command = command.trim();
    let command = match command.strip_prefix("cd ").and_then(|rest| rest.split_once("&&")) {
        Some((folder, rest)) if stages(folder).is_some_and(|s| s.len() == 1) => rest,
        _ => command,
    };
    let mut stages = stages(command.trim().trim_end_matches("2>/dev/null"))?.into_iter();
    let mut words = stages.next()?;
    let program = words.first()?.clone();
    let file = |mut files: Vec<String>| {
        let path = files.pop().filter(|_| files.is_empty())?;
        Some(Printed::File { path: path.into(), from: None })
    };
    let printed = match program.as_str() {
        "rg" | "grep" => {
            let numbered = words.iter().any(|w| {
                w == "--line-number" || (w.starts_with('-') && !w.starts_with("--") && w.contains('n'))
            });
            let mut named: Vec<String> = words.drain(1..).filter(|w| !w.starts_with('-')).collect();
            let path = if named.len() > 1 { named.pop()? } else { String::new() };
            Printed::Found { path: path.into(), numbered }
        }
        _ => file(files_shown(&words)?)?,
    };
    // What only leaves lines out changes nothing about the others.
    stages.all(|words| files_shown(&words).is_some_and(|f| f.is_empty())).then_some(printed)
}

/// The files that `cat`, `sed -n 1,9p` and the like are given.
fn files_shown(words: &[String]) -> Option<Vec<String>> {
    let (program, args) = words.split_first()?;
    let mut files = Vec::new();
    let mut args = args.iter();
    match program.as_str() {
        "cat" | "nl" => files.extend(args.filter(|a| !a.starts_with('-')).cloned()),
        "head" | "tail" => {
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "-n" | "-c" => drop(args.next()),
                    _ if arg.starts_with('-') => {}
                    _ => files.push(arg.clone()),
                }
            }
        }
        "sed" => {
            let lines = |s: &String| {
                s.ends_with('p') && s.bytes().all(|b| b.is_ascii_digit() || b",$;p ".contains(&b))
            };
            args.next().filter(|a| *a == "-n")?;
            args.next().filter(|a| lines(a))?;
            files.extend(args.cloned());
        }
        _ => return None,
    }
    Some(files)
}

/// The words of a pipeline. `None` if the shell does more with it than run it.
fn stages(command: &str) -> Option<Vec<Vec<String>>> {
    let mut stages = vec![Vec::new()];
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some('"'), '\\') => word.get_or_insert_default().extend([c, chars.next()?]),
            (Some(_), _) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, ' ' | '\t') => stages.last_mut()?.extend(word.take()),
            (None, '|') => {
                stages.last_mut()?.extend(word.take());
                stages.push(Vec::new());
            }
            (None, ';' | '&' | '<' | '>' | '$' | '`' | '(' | ')' | '{' | '}' | '*' | '?' | '\\' | '\n') => {
                return None;
            }
            _ => word.get_or_insert_default().push(c),
        }
    }
    stages.last_mut()?.extend(word);
    (quote.is_none() && stages.iter().all(|s| !s.is_empty())).then_some(stages)
}

/// A path without the lines asked for, as in `a.rs:5-9`.
fn file_of(path: &str) -> &str {
    let name = path.rfind('/').map_or(0, |at| at + 1);
    path[name..].find(':').filter(|at| *at > 0).map_or(path, |at| &path[..name + at])
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Code,
    /// Code that was searched for, unlike what is around it.
    Hit,
    File,
    Folder,
    /// Lines left out.
    Gap,
    /// Words of the tool.
    Note,
}

/// A line, by what is where in it. What none of the ranges has is only there to part them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    what: What,
    path: Range<usize>,
    number: Range<usize>,
    text: Range<usize>,
    /// The line it is of `Read::files[file]`.
    at: usize,
    file: usize,
}

impl Line {
    fn new(what: What, text: Range<usize>) -> Self {
        Self { what, path: 0..0, number: 0..0, text, at: 0, file: 0 }
    }

    fn is_code(&self) -> bool {
        matches!(self.what, What::Code | What::Hit)
    }
}

struct Read<'a> {
    lines: Vec<Line>,
    files: Vec<&'a str>,
    /// Numbers have a column of their own, instead of following a path.
    column: bool,
}

/// The number at `from` in a line, and the last one if it stands for several, as in `12-15`.
fn number_at(line: &str, from: usize) -> Option<(Range<usize>, usize, usize)> {
    let digits = |from: usize| {
        let len = line[from..].bytes().take_while(u8::is_ascii_digit).count();
        Some((from + len, line[from..from + len].parse::<usize>().ok()?))
    };
    let (mut end, first) = digits(from)?;
    let mut last = first;
    if line[end..].starts_with('-')
        && let Some((to, n)) = digits(end + 1)
        && n > first
        && line[to..].starts_with(':')
    {
        (end, last) = (to, n);
    }
    Some((from..end, first, last))
}

/// The path in `[path#1A2B]`, with which omp starts a file.
fn tagged(line: &str) -> Option<Range<usize>> {
    let path = untagged(line.strip_prefix('[')?.strip_suffix(']')?)?;
    Some(1..1 + path.len())
}

fn untagged(path: &str) -> Option<&str> {
    let (path, tag) = path.rsplit_once('#')?;
    (!path.is_empty() && tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_hexdigit())).then_some(path)
}

fn is_gap(line: &str) -> bool {
    matches!(line.trim(), "…" | "..." | "--")
}

fn read<'a>(lines: &[&'a str], printed: &'a Printed<'_>) -> Option<Read<'a>> {
    match printed {
        Printed::File { path, from } => Some(read_file(lines, path, *from)),
        Printed::Found { path, numbered } => read_found(lines, path, *numbered),
    }
}

fn read_file<'a>(lines: &[&'a str], path: &'a str, from: Option<usize>) -> Read<'a> {
    let mut read = Read { lines: Vec::with_capacity(lines.len()), files: vec![path], column: true };
    if lines.first().is_some_and(|l| tagged(l).is_some()) {
        let mut last = 0;
        for line in lines {
            let numbered = number_at(line, 0)
                .filter(|(n, first, _)| *first > last && line[n.end..].starts_with([':', '|']));
            read.lines.push(if let Some((number, first, end)) = numbered {
                last = end;
                let text = number.end + 1..line.len();
                let file = read.files.len() - 1;
                Line { number, at: first, file, ..Line::new(What::Code, text) }
            } else if let Some(path) = tagged(line) {
                last = 0;
                read.files.push(&line[path.clone()]);
                Line { path, ..Line::new(What::File, 0..line.len()) }
            } else {
                let what = if is_gap(line) { What::Gap } else { What::Note };
                Line::new(what, 0..line.len())
            });
        }
        return read;
    }

    // Codex says how the command went before what it printed, and a long output has lost its start.
    let told = ["Script completed", "Chunk ID: ", "Wall time", "Exit code: "];
    let start = match lines.first() {
        Some(first) if told.iter().any(|t| first.starts_with(t)) => {
            let output = lines.iter().take(8).position(|l| *l == "Output:").map_or(0, |at| at + 1);
            // A script's own output is set apart by an empty line.
            let apart = first.starts_with("Script") && lines.get(output).is_some_and(|l| l.is_empty());
            output + usize::from(output > 0 && apart)
        }
        Some(&"…") => 1,
        _ => 0,
    };
    read.lines.extend(lines[..start].iter().map(|l| Line::new(What::Note, 0..l.len())));
    let lines = &lines[start..];

    // The number of a line, the sign after it, and where the text begins.
    let numbered = |line: &str| {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let named = usize::from(line[indent..].starts_with('L'));
        let (number, first, _) = number_at(line, indent + named)?;
        let signs: &[&'static str] = if named == 1 { &[": "] } else { &["→", "\t"] };
        let sign = *signs.iter().find(|s| line[number.end..].starts_with(**s))?;
        Some((first, sign, number.clone(), number.end + sign.len()))
    };
    let begin = lines.first().and_then(|l| {
        let (first, sign, number, _) = numbered(l)?;
        let expected = first == from.unwrap_or(1);
        // The first column of a table may count too, but isn't set as `cat -n` and `nl` do.
        let clear = expected || sign != "\t" || number.end >= 6;
        let goes_on = lines.get(1).map(|l| numbered(l).is_some_and(|(n, s, ..)| n == first + 1 && s == sign));
        (clear && goes_on.unwrap_or(expected)).then_some((first, sign))
    });
    if let Some((first, sign)) = begin {
        let mut next = first;
        for line in lines {
            read.lines.push(match numbered(line).filter(|(n, s, ..)| *n == next && *s == sign) {
                Some((at, _, number, text)) => {
                    next += 1;
                    Line { number, at, ..Line::new(What::Code, text..line.len()) }
                }
                // An empty line at the end has lost its sign with the space around the output.
                None if read.lines.len() + 1 == start + lines.len()
                    && line.trim_start_matches(' ').parse() == Ok(next) =>
                {
                    let number = line.len() - line.trim_start_matches(' ').len()..line.len();
                    Line { number, at: next, ..Line::new(What::Code, line.len()..line.len()) }
                }
                None => Line::new(What::Note, 0..line.len()),
            });
        }
        return read;
    }

    read.column = false;
    let count = lines.len();
    for (n, line) in lines.iter().enumerate() {
        // Such as `[Showing lines 1-300 of 990]`.
        let is_note = (n == 0 || n + 1 == count)
            && line.starts_with('[')
            && line.ends_with(']')
            && line.contains(' ');
        let what = if is_note { What::Note } else { What::Code };
        read.lines.push(Line { at: n + 1, ..Line::new(what, 0..line.len()) });
    }
    read
}

/// What omp's searches put before a line: `*` if it was found, a space if it is around one.
fn marked_number(line: &str) -> Option<(What, Range<usize>, usize)> {
    let what = match line.as_bytes().first()? {
        b'*' => What::Hit,
        b' ' => What::Code,
        _ => return None,
    };
    let (number, at, _) = number_at(line, 1)?;
    line[number.end..].starts_with([':', '|']).then_some((what, number, at))
}

/// A line `grep -n` found: where its path ends, and its number.
fn hit(line: &str) -> Option<(usize, Range<usize>, usize)> {
    let (path, number, at) = line.match_indices(':').find_map(|(path, _)| {
        let (number, at, _) = number_at(line, path + 1)?;
        line[number.end..].starts_with(':').then_some((path, number, at))
    })?;
    let named = &line[..path];
    (named.contains(['/', '.']) && !named.contains(char::is_whitespace)).then_some((path, number, at))
}

/// The same for a line around one in one of the files `known`, which has `-` in place of `:`.
fn around(line: &str, known: &[&str]) -> Option<(usize, Range<usize>, usize)> {
    known.iter().find_map(|path| {
        line.strip_prefix(path)?.strip_prefix('-')?;
        let (number, at, _) = number_at(line, path.len() + 1)?;
        line[number.end..].starts_with('-').then_some((path.len(), number, at))
    })
}

fn is_path(line: &str) -> bool {
    !line.is_empty() && !line.contains(char::is_whitespace) && !line.contains("://")
}

fn read_found<'a>(lines: &[&'a str], path: &'a str, numbered: bool) -> Option<Read<'a>> {
    let mut read = Read { lines: Vec::with_capacity(lines.len()), files: vec![path], column: true };
    let first = lines.first()?;
    let omp = lines.iter().any(|l| l.starts_with('*') && marked_number(l).is_some());
    let listed = first.starts_with("# ") && first.ends_with('/');
    let opencode = !omp && lines.iter().any(|l| l.starts_with("  Line "));
    // Of a single file only the numbers are told.
    let bare = |line: &str| number_at(line, 0).filter(|(n, ..)| line[n.end..].starts_with([':', '-']));
    let single = numbered && {
        let mut numbers = lines.iter().take(3).filter(|l| !is_gap(l)).map(|l| bare(l).map(|(_, at, _)| at));
        // Times of day begin like this too, but don't count.
        let first = numbers.next().flatten();
        first.is_some() && numbers.next().is_none_or(|next| next > first)
    };
    let mut known: Vec<&str> = Vec::new();
    if numbered && !(omp || listed || opencode || single) {
        for line in lines {
            if let Some((path, ..)) = hit(line).filter(|(path, ..)| !known.contains(&&line[..*path])) {
                known.push(&line[..path]);
            }
        }
        known.sort_by_key(|path| path.len());
    }
    let mut last = 0;
    for line in lines {
        let whole = 0..line.len();
        let file = read.files.len() - 1;
        let code = |what, number: Range<usize>, at, sign: usize| {
            Line { number: number.clone(), at, file, ..Line::new(what, number.end + sign..line.len()) }
        };
        let other = if is_gap(line) { What::Gap } else { What::Note };
        let read_line = if omp || listed {
            let depth = line.bytes().take_while(|b| *b == b'#').count();
            if let Some((what, number, at)) = marked_number(line).filter(|(.., at)| omp && *at > last) {
                last = at;
                code(what, number, at, 1)
            } else if let Some(path) = tagged(line) {
                last = 0;
                read.files.push(&line[path.clone()]);
                Line { path, ..Line::new(What::File, whole) }
            } else if (1..=9).contains(&depth) && line[depth..].starts_with(' ') {
                last = 0;
                let named = &line[depth + 1..];
                let named = untagged(named).unwrap_or(named);
                read.files.push(named);
                let what = if named.ends_with('/') { What::Folder } else { What::File };
                Line { path: depth + 1..depth + 1 + named.len(), ..Line::new(what, whole) }
            } else if !omp && is_path(line) {
                Line { path: whole.clone(), ..Line::new(What::File, whole) }
            } else {
                Line::new(other, whole)
            }
        } else if opencode {
            let number = line.strip_prefix("  Line ").and_then(|_| number_at(line, 7));
            if let Some((number, at, _)) = number.filter(|(n, ..)| line[n.end..].starts_with(": ")) {
                code(What::Hit, number, at, 2)
            } else if let Some(path) = line.strip_suffix(':').filter(|p| p.contains('/')) {
                read.files.push(path);
                Line { path: 0..path.len(), ..Line::new(What::File, whole) }
            } else {
                Line::new(other, whole)
            }
        } else if single {
            match bare(line).filter(|(_, at, _)| *at > last) {
                Some((number, at, _)) => {
                    last = at;
                    let what = if line[number.end..].starts_with(':') { What::Hit } else { What::Code };
                    code(what, number, at, 1)
                }
                None => Line::new(other, whole),
            }
        } else {
            read.column = false;
            let found = around(line, &known)
                .map(|found| (What::Code, found))
                .or_else(|| Some((What::Hit, hit(line)?)));
            if let Some((what, (path, number, at))) = found.filter(|_| numbered) {
                if file == 0 || read.files[file] != &line[..path] {
                    read.files.push(&line[..path]);
                }
                let file = read.files.len() - 1;
                let text = number.end + 1..line.len();
                Line { path: 0..path, number, at, file, ..Line::new(what, text) }
            } else if line.contains(['/', '.']) && is_path(line) {
                Line { path: whole.clone(), ..Line::new(What::File, whole) }
            } else {
                Line::new(other, whole)
            }
        };
        read.lines.push(read_line);
    }
    read.lines.iter().any(|l| !matches!(l.what, What::Note | What::Gap)).then_some(read)
}

/// Leaves the colours of code and takes its bold: steps are not to stand out from the answer.
pub fn calm(marks: &mut Marks) {
    marks.iter_mut().for_each(|(_, style)| style.font_weight = None);
}

/// The colours of the code among `lines`, for each its own, and whether `most` bytes were enough.
fn colours(lines: &[&str], read: &Read<'_>, most: usize, dark: bool) -> (Vec<Marks>, bool) {
    let mut bytes = 0;
    let fits = lines.iter().take_while(|line| {
        bytes += line.len() + 1;
        bytes <= most
    });
    let (count, all) = (fits.count(), lines.len());
    let lines = &lines[..count];
    let mut out = vec![Marks::new(); all];
    let mut at = 0;
    while at < lines.len() {
        let first = &read.lines[at];
        // What is left out may have ended what was begun, so each part starts anew.
        let count = read.lines[at..lines.len()]
            .iter()
            .enumerate()
            .take_while(|(n, l)| l.is_code() && l.file == first.file && l.at == first.at + n)
            .count();
        if count > 0 {
            let mut rows: Vec<CodeRow> = (at..at + count)
                .map(|n| CodeRow::new(RowKind::Context, None, &lines[n][read.lines[n].text.clone()]))
                .collect();
            highlight_rows(&mut rows, Path::new(read.files[first.file]), dark);
            rows.iter_mut().for_each(|row| calm(&mut row.marks));
            for (n, row) in rows.into_iter().enumerate() {
                let from = read.lines[at + n].text.start;
                out[at + n] = row.marks;
                for (range, _) in &mut out[at + n] {
                    *range = range.start + from..range.end + from;
                }
            }
        }
        at += count.max(1);
    }
    (out, lines.len() == all)
}

// ---------------------------------------------------------------------------
// Showing
// ---------------------------------------------------------------------------

/// The part of a text that shows: a few of its lines, the last ones if `from_end`, or all.
pub struct Excerpt<'a> {
    pub text: String,
    /// Every line, and those that show with where they are in `text`.
    pub all: Vec<&'a str>,
    pub lines: Vec<(usize, Range<usize>)>,
    pub hidden: usize,
    /// Some line shows only in part.
    pub is_cut: bool,
}

pub fn excerpt(text: &str, limit: usize, from_end: bool, whole: bool) -> Excerpt<'_> {
    let all: Vec<&str> = text.lines().collect();
    let hidden = if all.len() > limit + 1 { all.len() - limit } else { 0 };
    let few = if from_end { hidden..all.len() } else { 0..all.len() - hidden };
    let cut = |line: &str| line.char_indices().nth(LINE_CHARS).map(|(at, _)| at);
    let is_cut = few.clone().any(|n| cut(all[n]).is_some());
    let mut shown = String::new();
    let mut lines = Vec::new();
    for n in if whole { 0..all.len() } else { few } {
        if !shown.is_empty() {
            shown.push('\n');
        }
        let from = shown.len();
        match cut(all[n]).filter(|_| !whole) {
            Some(at) => {
                shown.push_str(&all[n][..at]);
                shown.push('…');
            }
            None => shown.push_str(all[n]),
        }
        lines.push((n, from..shown.len()));
    }
    Excerpt { text: shown, all, lines, hidden, is_cut }
}

/// Lines that begin at the same place, laid out as one text: an element for each would be slow.
pub struct Block {
    pub text: SharedString,
    pub marks: Marks,
    pub lines: Arc<[PartLine]>,
    /// It is code beside its numbers, and not what tells about it.
    pub in_column: bool,
}

/// What shows of a print, ready to be drawn.
pub struct Shown {
    /// As printed, which is also what is copied.
    pub text: SharedString,
    /// For all of `text`, unless there are blocks.
    pub marks: Marks,
    pub blocks: Vec<Block>,
    /// The most characters a number has.
    pub digits: usize,
    pub hidden: usize,
    pub is_cut: bool,
    /// The rest of its colours is on the way.
    pub unfinished: bool,
}

/// By a hash of what is shown and how. `None` for what can't be read.
static SHOWN: LazyLock<Mutex<HashMap<u64, Option<Arc<Shown>>>>> = LazyLock::new(Default::default);

/// Reads and colours what shows of `text`, once. What takes long is coloured in the background.
pub fn shown(
    text: &str,
    printed: &Printed<'_>,
    limit: usize,
    from_end: bool,
    whole: bool,
    th: KarasTheme,
) -> Option<Arc<Shown>> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (text, printed, limit, from_end, whole, th.id, th.dark).hash(&mut hasher);
    let key = hasher.finish();
    if let Some(hit) = SHOWN.lock().get(&key) {
        return hit.clone();
    }
    let (copy, form) = (text.to_string(), printed.to_owned());
    aside(true, move || {
        let make = move |most| show(&copy, &form, limit, from_end, whole, most, th).map(Arc::new);
        let first = make(FIRST_BYTES);
        let unfinished = first.as_ref().is_some_and(|shown| shown.unfinished);
        keep(key, first);
        if unfinished {
            aside(false, move || keep(key, make(usize::MAX)));
        }
    });
    if let Some(hit) = SHOWN.lock().get(&key) {
        return hit.clone();
    }
    let plain = show(text, printed, limit, from_end, whole, 0, th).map(Arc::new);
    // Its colours may have come meanwhile.
    SHOWN.lock().entry(key).or_insert(plain).clone()
}

fn keep(key: u64, made: Option<Arc<Shown>>) {
    let mut cache = SHOWN.lock();
    if cache.len() >= MAX_CACHED {
        cache.clear();
    }
    cache.insert(key, made);
}

fn show(
    text: &str,
    printed: &Printed<'_>,
    limit: usize,
    from_end: bool,
    whole: bool,
    most: usize,
    th: KarasTheme,
) -> Option<Shown> {
    let part = excerpt(text, limit, from_end, whole);
    let read = read(&part.all, printed)?;
    let end = part.lines.last().map_or(0, |(n, _)| n + 1);
    let (mut colours, finished) = colours(&part.all[..end], &read, most, th.dark);

    let faint = with_alpha(th.muted_fg, 0.6);
    let mut marks = Marks::new();
    let has_numbers = read.column && part.lines.iter().any(|(n, _)| !read.lines[*n].number.is_empty());
    let mut digits = 0;
    let mut blocks: Vec<(bool, String, Marks, Vec<PartLine>)> = Vec::new();
    for (n, at) in &part.lines {
        let line = &read.lines[*n];
        let is_cut = part.text[at.clone()] != *part.all[*n];
        // A line may be cut before its text even begins.
        let kept = at.len() - if is_cut { '…'.len_utf8() } else { 0 };
        let fit = |r: &Range<usize>| r.start.min(kept)..r.end.min(kept);
        let mut own: Marks = Vec::new();
        let mut mark = |range: Range<usize>, color: Hsla| {
            let range = fit(&range);
            if !range.is_empty() {
                own.push((range, HighlightStyle::color(color)));
            }
        };
        let number_color = if line.what == What::Hit { th.fg_secondary } else { faint };
        match line.what {
            What::File => {
                // The name says more than the folders it is in.
                let path = &part.all[*n][line.path.clone()];
                let name = line.path.start + path.rfind('/').map_or(0, |at| at + 1);
                mark(0..line.path.start, faint);
                mark(line.path.start..name, th.muted_fg);
                mark(line.path.end..usize::MAX, faint);
            }
            What::Folder => mark(0..usize::MAX, th.muted_fg),
            What::Gap => mark(0..usize::MAX, faint),
            What::Note => mark(0..usize::MAX, th.muted_fg),
            What::Code | What::Hit if !read.column => {
                mark(0..line.path.end, th.muted_fg);
                mark(line.path.end..line.number.start, faint);
                mark(line.number.clone(), number_color);
                mark(line.number.end..line.text.start, faint);
            }
            What::Code | What::Hit => {}
        }
        for (range, style) in std::mem::take(&mut colours[*n]) {
            let range = fit(&range);
            if !range.is_empty() {
                own.push((range, style));
            }
        }
        if !read.column {
            marks.extend(own.into_iter().map(|(r, style)| (at.start + r.start..at.start + r.end, style)));
            continue;
        }
        let shows = match line.what {
            // Without the signs around it.
            What::File | What::Folder => {
                let tag = part.all[*n][line.path.end..].trim_end_matches(']').len();
                fit(&(line.path.start..line.path.end + tag))
            }
            _ => line.text.start.min(kept)..at.len(),
        };
        let in_column = has_numbers && (line.is_code() || line.what == What::Gap);
        if blocks.last().is_none_or(|(column, ..)| *column != in_column) {
            blocks.push((in_column, String::new(), Marks::new(), Vec::new()));
        }
        let (_, text, marks, lines) = blocks.last_mut()?;
        if !lines.is_empty() {
            text.push('\n');
        }
        let from = text.len();
        text.push_str(&part.text[at.start + shows.start..at.start + shows.end]);
        marks.extend(own.into_iter().filter_map(|(r, style)| {
            let (start, end) = (r.start.max(shows.start), r.end.min(shows.end));
            (start < end).then(|| (from + start - shows.start..from + end - shows.start, style))
        }));
        let number = Some(fit(&line.number)).filter(|r| line.is_code() && !r.is_empty()).map(|r| {
            digits = digits.max(r.len());
            let at = at.start + r.start..at.start + r.end;
            LineNumber { text: part.text[at.clone()].to_string().into(), at, color: number_color }
        });
        lines.push(PartLine { from, shows: at.start + shows.start..at.start + shows.end, number });
    }
    let blocks = blocks.into_iter().map(|(in_column, text, marks, lines)| Block {
        // An empty text would have no height.
        text: if text.is_empty() { SharedString::new_static(" ") } else { text.into() },
        marks,
        lines: lines.into(),
        in_column,
    });
    Some(Shown {
        text: part.text.into(),
        marks,
        blocks: blocks.collect(),
        digits,
        hidden: part.hidden,
        is_cut: part.is_cut,
        unfinished: !finished,
    })
}

#[cfg(test)]
mod tests {
    use gpui::WindowAppearance;
    use karas_core::system::config::KarasConfig;
    use serde_json::{Value, json};

    use super::*;

    fn call(name: &str, input: Value) -> ToolCall {
        ToolCall { name: name.into(), input, done: true, ..Default::default() }
    }

    fn shows(tc: &ToolCall, output: &str) -> Option<Shown> {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        show(output, &printed_by(tc)?, 6, false, true, usize::MAX, th)
    }

    /// What is drawn of an output: the number of each line and its text.
    fn drawn(tc: &ToolCall, output: &str) -> Vec<(String, String)> {
        let shown = shows(tc, output).expect("it can be read");
        assert_eq!(shown.text, output, "what is copied");
        let line = |block: &Block, line: &PartLine| {
            let number = line.number.as_ref().map_or_else(String::new, |n| n.text.to_string());
            assert!(line.number.as_ref().is_none_or(|n| shown.text[n.at.clone()] == *n.text));
            let text = block.text[line.from..].split('\n').next().unwrap();
            let text = if line.shows.is_empty() { "" } else { text };
            assert_eq!(text, &shown.text[line.shows.clone()]);
            (number, text.to_string())
        };
        shown.blocks.iter().flat_map(|b| b.lines.iter().map(move |l| line(b, l))).collect()
    }

    fn rows(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect()
    }

    /// The colour of `part` where it is first in what shows.
    fn colour_of(shown: &Shown, part: &str) -> Option<Hsla> {
        let find = |text: &str, marks: &Marks| {
            let at = text.find(part)?;
            marks.iter().find(|(r, _)| r.start <= at && at + part.len() <= r.end)?.1.color
        };
        if shown.blocks.is_empty() {
            return find(&shown.text, &shown.marks);
        }
        shown.blocks.iter().find_map(|b| find(&b.text, &b.marks))
    }

    #[test]
    fn the_numbers_of_every_agent_are_told_from_the_text() {
        let omp = call("read", json!({ "path": "src/a.rs:9-30" }));
        assert_eq!(
            drawn(&omp, "[src/a.rs#7F28]\n9:fn a() {\n10:\n…\n12-15:fn b() { … }\n16:    3:4\n\n[Showing lines 9-16]"),
            rows(&[
                ("", "src/a.rs#7F28"),
                ("9", "fn a() {"),
                ("10", ""),
                ("", "…"),
                ("12-15", "fn b() { … }"),
                ("16", "    3:4"),
                ("", ""),
                ("", "[Showing lines 9-16]"),
            ])
        );
        let claude = call("Read", json!({ "file_path": "/w/a.py", "offset": 9 }));
        for sign in ["\t", "→"] {
            assert_eq!(
                drawn(&claude, &format!("     9{sign}def a():\n    10{sign}\t'三'\n\n<system-reminder>")),
                rows(&[("9", "def a():"), ("10", "\t'三'"), ("", ""), ("", "<system-reminder>")])
            );
        }
        assert_eq!(drawn(&claude, "9\ta\n10\tb\n11"), rows(&[("9", "a"), ("10", "b"), ("11", "")]));
        assert_eq!(drawn(&claude, "9\ta\n10\tb\n12"), rows(&[("9", "a"), ("10", "b"), ("", "12")]));
        let codex = call("Bash", json!({ "command": "cd /w && nl -ba a.py | sed -n '99,100p'" }));
        assert_eq!(
            drawn(&codex, "Chunk ID: 1a\nWall time: 0.1 seconds\nOutput:\n    99\ta = 1\n   100\tb = 2")[3..],
            rows(&[("99", "a = 1"), ("100", "b = 2")])
        );
        let script = "const r = await tools.exec_command({cmd:\"sed -n '5,6p' a.py\",\"workdir\":\"/w\"}); text(r.output);\n";
        let codex = call("exec", json!({ "input": script }));
        let output = "Script completed\nWall time 0.1 seconds\nOutput:\n\nimport a\n# b";
        let shown = shows(&codex, output).unwrap();
        assert!(shown.text == output && colour_of(&shown, "import") != colour_of(&shown, "# b"));
        assert_eq!(colour_of(&shown, "Script completed"), colour_of(&shown, "Output:"));
        for other in ["text(JSON.stringify(r));", "text(r.output); text(1)", ""] {
            let script = script.replace("text(r.output);", other);
            assert!(printed_by(&call("exec", json!({ "input": script }))).is_none(), "{other}");
        }
        let codex = call("read_file", json!({ "file_path": "/w/a.py" }));
        assert_eq!(drawn(&codex, "L1: a = 1\nL2: b = 2"), rows(&[("1", "a = 1"), ("2", "b = 2")]));
    }

    #[test]
    fn what_only_looks_numbered_stays_as_it_is() {
        for (path, output) in [
            ("day.txt", "10:00 wake up\n11:00 work"),
            ("ids.tsv", "7\tseven\n8\teight"),
            ("ids.tsv", "1\tone\n3\tthree"),
            ("list.md", "1. one\n2. two"),
            ("a.rs", "\"→\""),
            ("a", "[a#1A2B] and more\n1:x"),
        ] {
            assert_eq!(drawn(&call("read", json!({ "path": path })), output), [], "{output}");
        }
        for output in ["No matches found", "10:30:01 begin\n10:30:02 end", "a b.rs:3:x", "* 12: x"] {
            assert!(shows(&call("grep", json!({ "pattern": "x" })), output).is_none(), "{output}");
        }
        let mut failed = call("read", json!({ "path": "a.rs" }));
        failed.is_error = true;
        assert!(printed_by(&failed).is_none());
        assert!(printed_by(&call("read", json!({ "path": "https://a.b/c.rs" }))).is_none());
    }

    #[test]
    fn what_was_found_is_told_from_where() {
        let omp = call("grep", json!({ "pattern": "x", "path": "src" }));
        let output = "# src/\n## a.rs#BDFF\n 9:let x = 1;\n*10:x\n...\n### b/\n#### c.py\n*3|x = '#'\n\nMore than 10 matches";
        assert_eq!(
            drawn(&omp, output),
            rows(&[
                ("", "src/"),
                ("", "a.rs#BDFF"),
                ("9", "let x = 1;"),
                ("10", "x"),
                ("", "..."),
                ("", "b/"),
                ("", "c.py"),
                ("3", "x = '#'"),
                ("", ""),
                ("", "More than 10 matches"),
            ])
        );
        let claude = call("Grep", json!({ "pattern": "x", "path": "/w/a.rs" }));
        assert_eq!(drawn(&claude, "9-let y;\n10:let x;\n--\n20:x"), rows(&[
            ("9", "let y;"),
            ("10", "let x;"),
            ("", "--"),
            ("20", "x"),
        ]));
        let opencode = "Found 1 matches\n/w/a.rs:\n  Line 12: let x;";
        assert_eq!(
            drawn(&claude, opencode),
            rows(&[("", "Found 1 matches"), ("", "/w/a.rs:"), ("12", "let x;")])
        );

        // With its path before each, a line stays whole.
        let output = "src/a-1-b.rs-9-// y\nsrc/a-1-b.rs:10:let x;\nc.py:3:# x";
        let shown = shows(&call("Grep", json!({ "pattern": "x" })), output).unwrap();
        assert!(shown.blocks.is_empty() && shown.text == output);
        let colours = ["src/a-1-b.rs", "10", "let", "// y", "# x"].map(|p| colour_of(&shown, p).unwrap());
        assert!(colours[0] != colours[1] && colours[1] != colours[2] && colours[2] != colours[3]);
        assert_eq!(colours[3], colours[4], "both are comments");
    }

    #[test]
    fn code_is_coloured_across_lines_and_from_the_middle_of_a_file() {
        let read = |path: &str, lines: &[&str]| {
            let numbered = lines.iter().enumerate().map(|(n, l)| format!("\n{}:{l}", n + 98));
            let output = format!("[{path}#1A2B]{}", numbered.collect::<String>());
            shows(&call("read", json!({ "path": path })), &output).unwrap()
        };
        let shown = read("a.rs", &["let a = \"one", "  two\";", "let b = 3; /* four", "  five */ let c;"]);
        let string = colour_of(&shown, "one").unwrap();
        assert_eq!(colour_of(&shown, "  two"), Some(string));
        assert_eq!(colour_of(&shown, "/* four"), colour_of(&shown, "  five */"));
        assert_ne!(colour_of(&shown, "let b"), Some(string));

        let shown = read("a.rs", &[" * it's the end", " */", "let a = 1; // five"]);
        assert_eq!(colour_of(&shown, " * it's the end"), colour_of(&shown, "// five"));
        assert_ne!(colour_of(&shown, "let"), colour_of(&shown, "// five"));
        let shown = read("a.ts", &["let a = 1;", "glob('src/**/*.ts');"]);
        assert_ne!(colour_of(&shown, "let"), colour_of(&read("a.ts", &["// a"]), "// a"));

        // What is left out ends what was begun.
        let output = "[a.rs#1A2B]\n1:let a = \"one\n…\n9:let b = 2;\n10:\"two\";";
        let shown = shows(&call("read", json!({ "path": "a.rs" })), output).unwrap();
        assert_ne!(colour_of(&shown, "let b"), Some(string));
    }

    #[test]
    fn a_long_output_shows_at_once_and_gets_the_rest_of_its_colours() {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        let line = "let a = \"one\"; // two";
        let lines: String = (1..400).map(|n| format!("\n{n}:{line}")).collect();
        let output = format!("[long.rs#1A2B]{lines}");
        let printed = Printed::File { path: "long.rs".into(), from: None };
        let start = std::time::Instant::now();
        let first = shown(&output, &printed, 6, false, true, th).unwrap();
        assert!(first.unfinished && first.text == output);
        let done = loop {
            let now = shown(&output, &printed, 6, false, true, th).unwrap();
            if !now.unfinished {
                break now;
            }
            assert!(start.elapsed().as_secs() < 60, "it is never done");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(done.text, output);
        let code = &done.blocks[1];
        assert_eq!(code.text, format!("\n{line}").repeat(399)[1..]);
        let last = code.text.rfind("// two").unwrap();
        let end = code.marks.iter().find(|(r, _)| r.contains(&last)).unwrap().1.color;
        assert_eq!(end, colour_of(&done, "// two"));
    }

    #[test]
    fn a_cut_line_keeps_what_shows_of_it() {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        let printed = Printed::File { path: "a.rs".into(), from: None };
        for wide in ["宽", "\"é", "// ", "x"] {
            let output = format!("[a.rs#1A2B]\n1:{}\n2:b", wide.repeat(900));
            let shown = show(&output, &printed, 6, false, false, usize::MAX, th).unwrap();
            assert_eq!(shown.text, excerpt(&output, 6, false, false).text);
            let code = &shown.blocks[1].text;
            assert!(shown.is_cut && code.ends_with("…\nb") && code.starts_with(wide), "{wide}");
        }
        // The path of this one alone is too long.
        let output = format!("{}.rs:12:let x;", "a/".repeat(900));
        let found = Printed::Found { path: "".into(), numbered: true };
        assert!(show(&output, &found, 6, false, false, usize::MAX, th).unwrap().text.ends_with('…'));
    }

    #[test]
    fn only_commands_that_just_show_a_file_print_code() {
        let path = |command: &str| match printed_by_command(command)? {
            Printed::File { path, .. } | Printed::Found { path, .. } => Some(path.into_owned()),
        };
        for (command, shown) in [
            ("sed -n '1,240p' src/a.rs", "src/a.rs"),
            ("cat \"my file.md\"", "my file.md"),
            ("cd /w && head -n 20 a.py", "a.py"),
            ("nl -ba a.go | sed -n '5,9p'", "a.go"),
            ("rg -n 'a|b\\(' src/a.rs | head -5", "src/a.rs"),
            ("grep -rn total shop 2>/dev/null", "shop"),
        ] {
            assert_eq!(path(command).as_deref(), Some(shown), "{command}");
        }
        for command in [
            "cat a.rs b.rs",
            "cat a.rs; ls",
            "cat a.rs | wc -l",
            "sed -i '' s/a/b/ a.rs",
            "sed -n 's/a/b/p' a.rs",
            "cat <<'E'\nx\nE",
            "cat $(which a)",
            "cargo test",
            "cat 'a.rs",
            "cat a.rs || x",
            "",
        ] {
            assert_eq!(path(command), None, "{command}");
        }
    }
}
