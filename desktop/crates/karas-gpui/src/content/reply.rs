//! Takes out of an answer what Markdown would garble: formulas, OpenUI cards and the blocks between
//! lines of `:::`. Each leaves a mark behind, so that it stays in the list or the quote it is in.

use gpui::{Hsla, rgb};
use karas_core::system::i18n::{Lang, tr};
use karas_core::transcript::embed::after_list_marks;

use crate::ui::theme::KarasTheme;

/// On both sides of the number of a piece. Nothing people type.
pub const MARK: char = '\u{10FFF0}';

/// An answer as Markdown, with the marks of its `pieces`.
#[derive(Default)]
pub struct Reply {
    pub text: String,
    pub pieces: Vec<Piece>,
}

pub struct Piece {
    /// As it was written, for where it turns out to be code.
    pub source: String,
    pub what: What,
}

pub enum What {
    InlineMath(String),
    Math(String),
    /// With the line of the answer its fence is in.
    OpenUi { block_line: usize, code: String },
    Block { callout: Option<Callout>, title: String, inner: Reply },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callout {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
    Insight,
}

impl Callout {
    fn named(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "note" | "info" => Self::Note,
            "tip" => Self::Tip,
            "important" => Self::Important,
            "warning" => Self::Warning,
            "caution" | "danger" => Self::Caution,
            "insight" => Self::Insight,
            _ => return None,
        })
    }

    pub fn title(self, lang: Lang) -> &'static str {
        match self {
            Self::Note => tr(lang, "Note", "说明"),
            Self::Tip => tr(lang, "Tip", "提示"),
            Self::Important => tr(lang, "Important", "重要"),
            Self::Warning => tr(lang, "Warning", "注意"),
            Self::Caution => tr(lang, "Caution", "小心"),
            Self::Insight => tr(lang, "Insight", "洞察"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Note => "icons/info.svg",
            Self::Tip => "icons/lightbulb.svg",
            Self::Important => "icons/message-square-warning.svg",
            Self::Warning => "icons/triangle-alert.svg",
            Self::Caution => "icons/shield-alert.svg",
            Self::Insight => "icons/sparkles.svg",
        }
    }

    pub fn color(self, th: KarasTheme) -> Hsla {
        match self {
            Self::Note => th.primary,
            Self::Tip => th.success,
            Self::Important => rgb(if th.dark { 0xb794f4 } else { 0x7c3aed }).into(),
            Self::Warning => th.warning,
            Self::Caution => th.danger,
            Self::Insight => rgb(if th.dark { 0x5ccfe6 } else { 0x0e7490 }).into(),
        }
    }
}

impl Reply {
    pub fn read(text: &str) -> Self {
        let lines = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
        Reader { lines, at: 0, over: Vec::new() }.read(&mut Vec::new())
    }

    /// Reads a title, in which nothing begins a block.
    pub fn read_line(line: &str) -> Self {
        let mut out = Self::default();
        out.text = out.inline_math(line);
        out
    }

    fn line(&mut self, line: &str) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(line);
    }

    fn piece(&mut self, source: String, what: What) -> String {
        self.pieces.push(Piece { source, what });
        format!("{MARK}{}{MARK}", self.pieces.len() - 1)
    }

    /// Takes the formulas in `\(…\)` out of a line.
    fn inline_math(&mut self, line: &str) -> String {
        let mut out = String::new();
        let (mut from, mut at) = (0, 0);
        while let Some(next) = line[at..].find(['`', '\\', ']']) {
            at += next;
            let rest = &line[at..];
            at += if rest.starts_with('`') {
                let code = rest.trim_start_matches('`');
                let ticks = &rest[..rest.len() - code.len()];
                code.find(ticks).map_or(ticks.len(), |end| end + ticks.len() * 2)
            } else if let Some(url) = rest.strip_prefix("](") {
                // It may have such brackets of its own.
                url.find(char::is_whitespace).unwrap_or(url.len()) + 2
            } else if let Some(formula) = rest.strip_prefix("\\(")
                && let Some(end) = formula.find("\\)")
                && !formula[..end].trim().is_empty()
            {
                out.push_str(&line[from..at]);
                let source = &rest[..end + 4];
                out.push_str(&self.piece(source.into(), What::InlineMath(formula[..end].trim().into())));
                from = at + source.len();
                source.len()
            } else {
                1 + rest[1..].chars().next().filter(|_| rest.starts_with('\\')).map_or(0, char::len_utf8)
            };
        }
        out.push_str(&line[from..]);
        out
    }
}

/// A block that is open, and what its lines begin with.
struct Open {
    colons: usize,
    quotes: usize,
    margin: usize,
}

/// The line without what the blocks around it put before it, `None` if the quote they are in is over.
fn inside<'a>(mut line: &'a str, open: &[Open]) -> Option<&'a str> {
    for block in open {
        for _ in 0..block.quotes {
            line = line.trim_start().strip_prefix('>')?;
            line = line.strip_prefix(' ').unwrap_or(line);
        }
        let blank = line.len() - line.trim_start_matches([' ', '\t']).len();
        line = &line[blank.min(block.margin)..];
    }
    Some(line)
}

pub fn fence_prefix(trimmed: &str) -> Option<(char, usize, &str)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    Some((first, count, &trimmed[count..]))
}

pub fn is_closing_fence(trimmed: &str, ch: char, min_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn closing_colons(body: &str) -> Option<usize> {
    (body.len() >= 3 && body.bytes().all(|b| b == b':')).then_some(body.len())
}

/// The colons, the name and the title a block begins with.
fn opening(body: &str) -> Option<(usize, &str, &str)> {
    let rest = body.trim_start_matches(':');
    let colons = body.len() - rest.len();
    let rest = rest.trim_start();
    let name = &rest[..rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '-').unwrap_or(rest.len())];
    let title = &rest[name.len()..];
    // Anything else after the colons is text.
    let is_name = Callout::named(name).is_some()
        || name.starts_with(|c: char| c.is_ascii_lowercase()) && !name.contains(|c: char| c.is_ascii_uppercase());
    if colons < 3 || !is_name || !(title.is_empty() || title.starts_with([' ', '\t', '[', '{'])) {
        return None;
    }
    let title = title.trim();
    let title = title.strip_prefix('[').and_then(|title| title.strip_suffix(']')).unwrap_or(title);
    Some((colons, name, title))
}

/// The marks display formulas are between. One that is written in a line with words is inline.
const MATH: [(&str, &str); 2] = [("$$", "$$"), ("\\[", "\\]")];

/// How many blocks may be in each other. Each more takes some of the stack wherever it is read or
/// drawn, and a log may have thousands that never end. What begins within so many, and its end, stay
/// as they were written.
const DEEPEST: usize = 8;

struct Reader<'a> {
    lines: Vec<&'a str>,
    at: usize,
    /// The colons of those that are open within the deepest block.
    over: Vec<usize>,
}

impl<'a> Reader<'a> {
    fn next(&mut self, open: &[Open]) -> Option<&'a str> {
        let line = inside(self.lines.get(self.at)?, open)?;
        self.at += 1;
        Some(line)
    }

    /// Reads up to the end of the last block that is open, or of the answer.
    fn read(&mut self, open: &mut Vec<Open>) -> Reply {
        let mut out = Reply::default();
        let mut fence: Option<(char, usize)> = None;
        // Where the text of the list items begins that the line may belong to.
        let mut items: Vec<usize> = Vec::new();
        let mut after_blank = true;
        let mut indented_code = false;
        while let Some(line) = self.next(open) {
            let from = self.at - 1;
            let unquoted = line.trim_start_matches([' ', '\t', '>']);
            if let Some((ch, len)) = fence {
                out.line(line);
                if is_closing_fence(unquoted, ch, len) {
                    fence = None;
                }
                continue;
            }
            let body = after_list_marks(unquoted);
            let prefix = &line[..line.len() - body.len()];
            let body = body.trim_end();
            if body.is_empty() {
                after_blank = true;
                out.line(line);
                continue;
            }
            let begins_item = body.len() < unquoted.trim_end().len();
            let quotes = prefix.matches('>').count();
            let indent = prefix.len() - prefix.trim_start_matches([' ', '\t']).len();
            if begins_item {
                items.retain(|at| *at <= indent);
            } else if after_blank && indent == 0 {
                items.clear();
            }
            let item = items.iter().rev().find(|at| **at <= indent).or(items.first()).copied().unwrap_or(0);
            indented_code = !begins_item && indent >= item + 4 && (after_blank || indented_code);
            after_blank = false;
            if begins_item && quotes == 0 {
                items.push(prefix.len());
            }

            if let Some((ch, len, info)) = fence_prefix(body)
                && !(ch == '`' && info.contains('`'))
            {
                if ch == '`' && info.split_whitespace().next().is_some_and(|l| l.eq_ignore_ascii_case("openui")) {
                    let code = self.openui(open, len);
                    let what = What::OpenUi { block_line: from + 1, code };
                    self.put(&mut out, from, prefix, item, what);
                } else {
                    fence = Some((ch, len));
                    out.line(line);
                }
                continue;
            }
            if let Some(formula) = self.formula(body, open) {
                self.put(&mut out, from, prefix, item, What::Math(formula));
                continue;
            }
            if indented_code {
                out.line(line);
                continue;
            }
            if let Some(colons) = closing_colons(body).filter(|_| !begins_item) {
                match self.ends(open, colons) {
                    Some(n) if n >= open.len() => {
                        self.over.truncate(n - open.len());
                        out.line(line);
                    }
                    Some(n) if n + 1 == open.len() => return out,
                    Some(_) => {
                        // It ends one around this one, which was never closed itself.
                        self.at -= 1;
                        return out;
                    }
                    None => out.line(""),
                }
                continue;
            }
            if let Some((colons, name, title)) = opening(body) {
                let closed = title.strip_suffix(":::").map(|title| title.trim_end_matches(':').trim_end());
                if open.len() < DEEPEST {
                    let inner = match closed {
                        Some(_) => Reply::default(),
                        None => {
                            let margin =
                                prefix.rfind('>').map_or(prefix.len(), |at| (prefix.len() - at).saturating_sub(2));
                            open.push(Open { colons, quotes, margin });
                            let inner = self.read(open);
                            open.pop();
                            self.over.clear();
                            inner
                        }
                    };
                    let title = closed.unwrap_or(title).to_string();
                    let what = What::Block { callout: Callout::named(name), title, inner };
                    self.put(&mut out, from, prefix, item, what);
                    continue;
                }
                if closed.is_none() {
                    self.over.push(colons);
                }
            }
            if self.at == self.lines.len() && is_begun(body, quotes) {
                continue;
            }
            let line = out.inline_math(line);
            out.line(&line);
        }
        out
    }

    /// Which of the open blocks so many colons end. Those in `over` follow the ones in `open`.
    fn ends(&self, open: &[Open], colons: usize) -> Option<usize> {
        let last = |is: &dyn Fn(usize) -> bool| {
            let over = self.over.iter().rposition(|n| is(*n)).map(|at| open.len() + at);
            over.or_else(|| open.iter().rposition(|block| is(block.colons)))
        };
        last(&|n| n == colons).or_else(|| last(&|n| n < colons))
    }

    /// Leaves the mark of a piece that began in the line `from` after `prefix`.
    fn put(&self, out: &mut Reply, from: usize, prefix: &str, item: usize, what: What) {
        let source = self.lines[from..self.at].join("\n");
        let mark = out.piece(source, what);
        let blank = prefix.trim_start_matches([' ', '\t']).is_empty();
        if !blank {
            out.line(&format!("{prefix}{mark}"));
            return;
        }
        // Apart from the text around it, which may be a table, yet in the item it is in.
        out.line("");
        out.line(&format!("{:item$}{mark}", ""));
        // What is indented too little for the item only belongs to it right below.
        if prefix.len() >= item {
            out.line("");
        }
    }

    fn openui(&mut self, open: &[Open], len: usize) -> String {
        let mut code: Vec<&str> = Vec::new();
        while let Some(line) = self.next(open) {
            if is_closing_fence(line.trim_start(), '`', len) {
                break;
            }
            code.push(line);
        }
        code.join("\n")
    }

    /// The formula that begins in a line, which may take the lines below, too.
    fn formula(&mut self, body: &str, open: &[Open]) -> Option<String> {
        let (begin, end) = MATH.into_iter().find(|(begin, _)| body.starts_with(begin))?;
        let first = &body[begin.len()..];
        if let Some(at) = first.find(end) {
            let is_alone = at + end.len() == first.len() && !first[..at].trim().is_empty();
            return is_alone.then(|| first[..at].trim().to_string());
        }
        if !first.is_empty() && !self.goes_on(first, end, open) {
            return None;
        }
        let mut lines = vec![first];
        let mut closed = false;
        while let Some(line) = self.next(open) {
            let text = line.trim_start_matches([' ', '\t', '>']).trim_end();
            if closing_colons(text).is_some_and(|colons| self.ends(open, colons).is_some()) {
                self.at -= 1;
                break;
            }
            if let Some(last) = text.strip_suffix(end) {
                lines.push(last);
                closed = true;
                break;
            }
            lines.push(if line.trim_start().starts_with('>') { text } else { line });
        }
        let formula = lines.join("\n");
        // While it is written, half of its end may be there.
        let formula = formula.strip_suffix(&end[..1]).filter(|_| !closed).unwrap_or(&formula);
        Some(formula.trim().to_string())
    }

    /// Whether what follows the mark in its line is a formula, as `$$ is the process` isn't.
    fn goes_on(&self, first: &str, end: &str, open: &[Open]) -> bool {
        for line in &self.lines[self.at..] {
            let text = inside(line, open).unwrap_or_default().trim();
            if text.is_empty() || text.ends_with(end) {
                return !text.is_empty();
            }
        }
        // It is still written.
        !first.starts_with(char::is_whitespace) || end != "$$"
    }
}

/// Whether the last line of an answer is a mark of which the rest isn't written yet.
fn is_begun(body: &str, quotes: usize) -> bool {
    matches!(body, ":" | "::" | "$" | "\\") || quotes > 0 && body.starts_with("[!") && !body.contains(']')
}
