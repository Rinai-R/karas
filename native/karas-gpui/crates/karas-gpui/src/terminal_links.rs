//! What ⌘-clicking a cell of the terminal opens: a link the program set (OSC 8), a web address or
//! a file named on screen.

use std::ops::Range;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use ghostty_vt::Terminal;
use ghostty_vt::screen::{CellWide, GridRef};
use ghostty_vt::terminal::{Point, PointCoordinate, PointSpace};
use karas_core::openui::resolve_image_path;

/// A line may wrap over this many rows before and after the one looked at.
const ROWS_AROUND: u32 = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLink {
    /// A URL, or the full path of a file that is there.
    pub target: String,
    /// Where it is in the viewport: row and columns.
    pub spans: Vec<(i64, Range<usize>)>,
    /// The program set it, so the text needn't say where it goes.
    pub hidden: bool,
}

impl TerminalLink {
    pub fn open(&self) {
        let path = Path::new(&self.target);
        let mut open = Command::new("open");
        // Opening a program would run it, and nothing on screen tells it from a text file.
        if path.is_absolute() && (is_program(path) || path.extension().is_some_and(|e| e == "app")) {
            open.arg("-R");
        }
        let _ = open.arg(&self.target).spawn();
    }
}

fn is_program(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// One cell of a line that may wrap over several rows.
struct Cell {
    text: String,
    uri: String,
    x: u16,
    y: u32,
}

/// The link at a cell of the viewport. `folder` is where the session's relative paths start,
/// `None` if its files are on another machine.
pub fn link_at(terminal: &Terminal, col: usize, row: usize, folder: Option<&str>) -> Option<TerminalLink> {
    let at = PointCoordinate { x: col as u16, y: row as u32 };
    let here = terminal.grid_ref(Point::Viewport(at)).ok()?;
    let y = terminal.point_from_grid_ref(&here, PointSpace::Screen).ok()??.y;
    let cells = line_around(terminal, y);
    let index = cells.iter().rposition(|cell| (cell.y, cell.x) <= (y, at.x))?;

    let (range, target, hidden) = if cells[index].uri.is_empty() {
        let (range, target) = named_at(&cells, index, folder)?;
        (range, target, false)
    } else {
        let uri = &cells[index].uri;
        let start = cells[..index].iter().rposition(|c| c.uri != *uri).map_or(0, |i| i + 1);
        let end = cells[index..].iter().position(|c| c.uri != *uri).map_or(cells.len(), |i| index + i);
        let target = if uri.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("file://")) {
            existing(uri, folder?)?
        } else if has_scheme(uri) {
            uri.clone()
        } else {
            return None;
        };
        (start..end, target, true)
    };

    let mut spans: Vec<(i64, Range<usize>)> = Vec::new();
    for (i, cell) in cells.iter().enumerate().take(range.end).skip(range.start) {
        let viewport_y = i64::from(cell.y) - i64::from(y) + row as i64;
        let start = cell.x as usize;
        // Up to the next cell, which is two columns away after a wide one.
        let end = cells.get(i + 1).filter(|next| next.y == cell.y).map_or(start + 1, |n| n.x as usize);
        match spans.last_mut() {
            Some((y, span)) if *y == viewport_y => span.end = end,
            _ => spans.push((viewport_y, start..end)),
        }
    }
    Some(TerminalLink { target, spans, hidden })
}

/// The cells of the line that row `y` of the screen is part of.
fn line_around(terminal: &Terminal, y: u32) -> Vec<Cell> {
    let row = |y: u32| {
        let at = PointCoordinate { x: 0, y };
        terminal.grid_ref(Point::Screen(at)).ok()?.row().ok()
    };
    let goes_on = |y: u32| row(y).is_some_and(|row| row.is_wrapped().unwrap_or(false));
    let (mut first, mut last) = (y, y);
    while first > 0 && y - first < ROWS_AROUND && goes_on(first - 1) {
        first -= 1;
    }
    while last - y < ROWS_AROUND && goes_on(last) {
        last += 1;
    }
    let cols = terminal.cols().unwrap_or(0);
    let mut cells = Vec::with_capacity(cols as usize * (last - first + 1) as usize);
    for y in first..=last {
        for x in 0..cols {
            let Ok(at) = terminal.grid_ref(Point::Screen(PointCoordinate { x, y })) else { break };
            let wide = at.cell().and_then(|cell| cell.wide()).unwrap_or(CellWide::Narrow);
            if matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
                continue;
            }
            cells.push(Cell { text: text_of(&at), uri: uri_of(&at), x, y });
        }
    }
    cells
}

fn text_of(at: &GridRef<'_>) -> String {
    let mut buf = ['\0'; 16];
    match at.graphemes(&mut buf) {
        Ok(len) if len > 0 => buf[..len].iter().collect(),
        _ => " ".to_string(),
    }
}

fn uri_of(at: &GridRef<'_>) -> String {
    if !at.cell().and_then(|cell| cell.has_hyperlink()).unwrap_or(false) {
        return String::new();
    }
    let mut buf = vec![0; 256];
    loop {
        match at.hyperlink_uri(&mut buf) {
            Ok(len) => return String::from_utf8_lossy(&buf[..len]).into_owned(),
            Err(ghostty_vt::Error::OutOfSpace { required }) if required > buf.len() => {
                buf.resize(required, 0);
            }
            Err(_) => return String::new(),
        }
    }
}

/// The address or file whose name covers the cell, and the cells it covers.
fn named_at(cells: &[Cell], index: usize, folder: Option<&str>) -> Option<(Range<usize>, String)> {
    let mut line = String::new();
    let mut starts = Vec::with_capacity(cells.len());
    for cell in cells {
        starts.push(line.len());
        line.push_str(&cell.text);
    }
    let at = starts[index];
    let (range, target) = match url_at(&line, at) {
        Some(range) => (range.clone(), line[range].to_string()),
        None => {
            let range = path_at(&line, at)?;
            let target = existing(&line[range.clone()], folder?)?;
            (range, target)
        }
    };
    let cell_of = |byte: usize| starts.partition_point(|start| *start < byte);
    Some((cell_of(range.start)..cell_of(range.end), target))
}

/// Characters of a web address. Chinese text often follows one without a space, so it ends where
/// ASCII does.
fn in_url(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c)
}

fn url_at(line: &str, at: usize) -> Option<Range<usize>> {
    ["https://", "http://"].iter().find_map(|scheme| {
        line.match_indices(scheme).find_map(|(start, _)| {
            let rest = &line[start..];
            let rest = &rest[..rest.find(|c| !in_url(c)).unwrap_or(rest.len())];
            let url = trim_end(rest);
            (url.len() > scheme.len() && (start..start + url.len()).contains(&at))
                .then(|| start..start + url.len())
        })
    })
}

/// Without the punctuation of the sentence around it. A bracket stays if it was opened within.
fn trim_end(mut text: &str) -> &str {
    let unopened = |text: &str, open: char, close: char| {
        text.matches(close).count() > text.matches(open).count()
    };
    while let Some(last) = text.chars().last() {
        let trim = match last {
            '.' | ',' | ';' | ':' | '\'' | '!' | '?' => true,
            ')' => unopened(text, '(', ')'),
            ']' => unopened(text, '[', ']'),
            _ => false,
        };
        if !trim {
            break;
        }
        text = &text[..text.len() - last.len_utf8()];
    }
    text
}

fn path_at(line: &str, at: usize) -> Option<Range<usize>> {
    let ends = |c: char| c.is_whitespace() || "\"'`<>()[]{}|│，。；：、！？（）「」《》“”".contains(c);
    if line[at..].starts_with(ends) {
        return None;
    }
    let start = line[..at].char_indices().rev().find(|(_, c)| ends(*c)).map_or(0, |(i, c)| i + c.len_utf8());
    let end = line[at..].find(ends).map_or(line.len(), |i| at + i);
    let name = line[start..end].trim_end_matches(['.', ',', ';', ':']);
    // A plain word isn't meant as a file, even where a folder is called that.
    (name.contains(['/', '.']) && at < start + name.len()).then(|| start..start + name.len())
}

/// The full path of `name`, if there is such a file. `name` may end in a line and a column.
fn existing(name: &str, folder: &str) -> Option<String> {
    let mut name = name;
    for _ in 0..3 {
        if let Some(path) = resolve_image_path(name, folder).filter(|path| path.exists()) {
            return Some(path.to_string_lossy().into_owned());
        }
        let (head, tail) = name.rsplit_once(':')?;
        if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        name = head;
    }
    None
}

fn has_scheme(uri: &str) -> bool {
    uri.split_once(':').is_some_and(|(scheme, rest)| {
        !rest.is_empty()
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_ends_where_the_sentence_goes_on() {
        let url = |line: &str, inside: &str| {
            url_at(line, line.find(inside).unwrap()).map(|range| line[range].to_string())
        };
        let line = "See (https://a.dev/docs/v1), and http://localhost:8080/api.";
        assert_eq!(url(line, "a.dev").as_deref(), Some("https://a.dev/docs/v1"));
        assert_eq!(url(line, "localhost").as_deref(), Some("http://localhost:8080/api"));
        assert_eq!(url(line, "(https"), None);
        assert_eq!(url(line, "and"), None);
        assert_eq!(url("url=[\"https://a.dev/x\"];", "a.dev").as_deref(), Some("https://a.dev/x"));
        assert_eq!(url("https://a.dev/Rust_(lang).", "a.dev").as_deref(), Some("https://a.dev/Rust_(lang)"));
        assert_eq!(url("看https://a.dev/x，然后", "a.dev").as_deref(), Some("https://a.dev/x"));
        assert_eq!(url("打开https://a.dev/x查看", "a.dev").as_deref(), Some("https://a.dev/x"));
        assert_eq!(url("hello https://", "https"), None);
    }

    #[test]
    fn a_file_is_found_by_its_name_with_or_without_a_line() {
        let dir = std::env::temp_dir().join(format!("karas-links-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        let folder = dir.to_string_lossy().into_owned();
        let file = |line: &str, inside: &str| {
            let range = path_at(line, line.find(inside).unwrap())?;
            existing(&line[range], &folder)
        };
        let full = Some(format!("{folder}/src/main.rs"));
        assert_eq!(file("at src/main.rs:3:14", "main"), full);
        assert_eq!(file("修改了（src/main.rs）。", "main"), full);
        assert_eq!(file(&format!("in {folder}/src/main.rs."), "main"), full);
        assert_eq!(file("in src/none.rs", "none"), None);
        assert_eq!(file("the src folder", "src"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
