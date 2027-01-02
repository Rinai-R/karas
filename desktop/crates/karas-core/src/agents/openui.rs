use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

const MAX_OPENUI_BYTES: usize = 64 * 1024;
const MAX_OPENUI_BUDGET: usize = 400;
const MAX_ECHO_BYTES: usize = 8192;

const ALLOWED_COMPONENTS: &[&str] = &[
    "Card",
    "Badge",
    "Metric",
    "Stat",
    "KPI",
    "Table",
    "Tabs",
    "Tab",
    "Form",
    "Choice",
    "Select",
    "Radio",
    "Input",
    "TextInput",
    "Textarea",
    "Checkbox",
    "Button",
    "Text",
    "Header",
    "Heading",
    "Alert",
    "Divider",
    "Row",
    "Col",
    "Stack",
    "Grid",
    "Steps",
    "Timeline",
    "Progress",
    "List",
    "Chart",
    "BarChart",
    "LineChart",
    "KeyValue",
];
const FILE_CARD_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "csv", "tsv", "ppt", "pptx", "rtf", "odt", "ods", "odp",
    "pages", "numbers", "key", "epub", "ipynb", "zip", "tar", "gz", "tgz", "7z", "rar", "dmg",
    "pkg", "mp4", "mov", "webm", "mp3", "wav", "m4a",
];

static RE_MD_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(!)?\[([^\[\]\n]+)\]\(([^)\n]+)\)").expect("valid markdown link regex")
});

static RE_SENT_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^\s*(?:✅\s*|[-*+]\s+)?Sent\s+(.+?)\s+to the user(?::.*)?\.?\s*$")
        .expect("valid sent line regex")
});

#[derive(Debug, Clone, PartialEq)]
pub struct OpenUiNode {
    pub kind: String,
    pub args: Vec<OpenUiValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OpenUiValue {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    List(Vec<OpenUiValue>),
    Node(Box<OpenUiNode>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenUiEcho {
    #[serde(rename = "messageId", alias = "message_id", default)]
    pub message_id: String,
    #[serde(rename = "blockLine", alias = "block_line", default)]
    pub block_line: usize,
    pub form: Option<String>,
    pub label: String,
    #[serde(default)]
    pub values: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCardRef {
    pub path: PathBuf,
    pub name: String,
    pub ext: String,
}

fn is_allowed_component(name: &str) -> bool {
    ALLOWED_COMPONENTS.contains(&name)
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parses Karas OpenUI DSL variable assignments (`id = Component(arg1, arg2, ...)`)
/// resolving variable references starting from `root`.
pub fn parse_openui(src: &str) -> Result<OpenUiNode, String> {
    let trimmed = src.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_OPENUI_BYTES {
        return Err("invalid OpenUI block size".to_string());
    }

    let normalized = trimmed.replace("\r\n", "\n");
    let mut bodies: HashMap<String, String> = HashMap::new();
    for raw in normalized.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            return Err(format!("expected binding line, got {line:?}"));
        };
        let name = lhs.trim();
        if !is_valid_ident(name) {
            return Err(format!("invalid identifier {name:?}"));
        }
        bodies.insert(name.to_string(), rhs.trim().to_string());
    }

    if !bodies.contains_key("root") {
        return Err("missing root binding".to_string());
    }

    let mut env = Resolver {
        bodies,
        resolved: HashMap::new(),
        visiting: HashSet::new(),
        budget: MAX_OPENUI_BUDGET,
    };

    let root = env.resolve("root")?;
    match root {
        OpenUiValue::Node(node) => Ok(*node),
        _ => Err("root must resolve to a UI component".to_string()),
    }
}

struct Resolver {
    bodies: HashMap<String, String>,
    resolved: HashMap<String, OpenUiValue>,
    visiting: HashSet<String>,
    budget: usize,
}

impl Resolver {
    fn resolve(&mut self, name: &str) -> Result<OpenUiValue, String> {
        if let Some(val) = self.resolved.get(name) {
            return Ok(val.clone());
        }
        if self.visiting.contains(name) {
            return Err(format!("cyclic reference to {name:?}"));
        }
        let Some(body) = self.bodies.get(name).cloned() else {
            return Err(format!("unknown binding {name:?}"));
        };

        self.visiting.insert(name.to_string());
        let toks = tokenize(&body)?;
        let mut pos = 0usize;
        let result = self.parse_value(&toks, &mut pos);
        self.visiting.remove(name);

        let val = result?;
        if pos != toks.len() {
            return Err(format!("trailing token {:?}", toks[pos]));
        }
        self.resolved.insert(name.to_string(), val.clone());
        Ok(val)
    }

    fn parse_value(&mut self, toks: &[String], pos: &mut usize) -> Result<OpenUiValue, String> {
        if *pos >= toks.len() {
            return Err("unexpected end of expression".to_string());
        }
        if self.budget == 0 {
            return Err("OpenUI evaluation budget exceeded".to_string());
        }
        self.budget -= 1;

        let tok = toks[*pos].as_str();
        *pos += 1;

        if tok == "[" {
            let list = self.parse_list(toks, pos, "]")?;
            return Ok(OpenUiValue::List(list));
        }
        if tok == "true" {
            return Ok(OpenUiValue::Bool(true));
        }
        if tok == "false" {
            return Ok(OpenUiValue::Bool(false));
        }
        if tok == "null" {
            return Ok(OpenUiValue::Null);
        }
        if tok.starts_with('"') {
            let s: String =
                serde_json::from_str(tok).map_err(|e| format!("invalid string literal: {e}"))?;
            return Ok(OpenUiValue::Str(s));
        }
        if let Some(first) = tok.bytes().next()
            && (first == b'-' || first.is_ascii_digit())
        {
            let f: f64 = tok
                .parse()
                .map_err(|_| format!("invalid number literal {tok:?}"))?;
            if !f.is_finite() {
                return Err(format!("non-finite number literal {tok:?}"));
            }
            return Ok(OpenUiValue::Num(f));
        }
        if is_valid_ident(tok) {
            if toks.get(*pos).map(String::as_str) == Some("(") {
                if !is_allowed_component(tok) {
                    return Err(format!("disallowed OpenUI component {tok:?}"));
                }
                *pos += 1;
                let args = self.parse_list(toks, pos, ")")?;
                return Ok(OpenUiValue::Node(Box::new(OpenUiNode {
                    kind: tok.to_string(),
                    args,
                })));
            }
            return self.resolve(tok);
        }

        Err(format!("unexpected token {tok:?}"))
    }

    fn parse_list(
        &mut self,
        toks: &[String],
        pos: &mut usize,
        end: &str,
    ) -> Result<Vec<OpenUiValue>, String> {
        let mut out = Vec::new();
        while *pos < toks.len() && toks[*pos] != end {
            let v = self.parse_value(toks, pos)?;
            out.push(v);
            if toks.get(*pos).map(String::as_str) == Some(",") {
                *pos += 1;
                continue;
            }
            break;
        }
        if toks.get(*pos).map(String::as_str) != Some(end) {
            return Err(format!("expected {end:?}"));
        }
        *pos += 1;
        Ok(out)
    }
}

fn tokenize(s: &str) -> Result<Vec<String>, String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        let ch = bytes[i];
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if ch == b'"' {
            let mut j = i + 1;
            let mut closed = false;
            while j < bytes.len() {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'"' {
                    j += 1;
                    closed = true;
                    break;
                }
                j += 1;
            }
            if !closed {
                return Err("unterminated string literal".to_string());
            }
            out.push(s[i..j].to_string());
            i = j;
            continue;
        }
        if matches!(ch, b'(' | b')' | b'[' | b']' | b',') {
            out.push((ch as char).to_string());
            i += 1;
            continue;
        }
        if ch == b'-' || ch.is_ascii_digit() {
            let mut j = i + 1;
            while j < bytes.len()
                && matches!(bytes[j], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
            {
                j += 1;
            }
            out.push(s[i..j].to_string());
            i = j;
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == b'_' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            out.push(s[i..j].to_string());
            i = j;
            continue;
        }
        let bad = s[i..].chars().next().unwrap_or('?');
        return Err(format!("unexpected character {bad:?}"));
    }

    Ok(out)
}

#[derive(Debug, Serialize)]
struct OpenUiSubmitWire<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(rename = "messageId")]
    message_id: &'a str,
    #[serde(rename = "blockLine")]
    block_line: usize,
    form: Option<&'a str>,
    label: &'a str,
    values: &'a BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct OpenUiEchoWire {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(rename = "messageId", alias = "message_id", default)]
    message_id: String,
    #[serde(rename = "blockLine", alias = "block_line", default)]
    block_line: usize,
    form: Option<String>,
    #[serde(default)]
    label: String,
    #[serde(default)]
    values: BTreeMap<String, serde_json::Value>,
}

/// Parses a user echo line of the form `OpenUI {"type":"openui.submit",...}`.
pub fn parse_openui_echo(text: &str) -> Option<OpenUiEcho> {
    let t = text.trim();
    if !t.starts_with("OpenUI {") || t.len() > MAX_ECHO_BYTES {
        return None;
    }
    let json_part = &t["OpenUI ".len()..];
    let wire: OpenUiEchoWire = serde_json::from_str(json_part).ok()?;
    if wire.kind != "openui.submit" || wire.label.is_empty() {
        return None;
    }
    Some(OpenUiEcho {
        message_id: wire.message_id,
        block_line: wire.block_line,
        form: wire.form,
        label: wire.label,
        values: wire.values,
    })
}

/// Builds the canonical `OpenUI {"type":"openui.submit",...}` user submission payload.
pub fn build_openui_submit_payload(
    message_id: &str,
    block_line: usize,
    form: Option<&str>,
    label: &str,
    values: &BTreeMap<String, serde_json::Value>,
) -> String {
    let wire = OpenUiSubmitWire {
        kind: "openui.submit",
        message_id,
        block_line,
        form,
        label,
        values,
    };
    let json = serde_json::to_string(&wire).unwrap_or_else(|_| "{}".to_string());
    format!("OpenUI {json}")
}

/// Resolves a local image or file path from markdown / agent output against `base_cwd`.
///
/// Supports `file://` URLs, `~/...`, absolute `/...`, and relative paths like
/// `../../../var/folders/.../preview.png` with clean lexical normalization even when
/// the file does not exist yet. Returns `None` for `http://`, `https://`, `data:`,
/// and other remote/non-file schemes.
pub fn resolve_image_path(src: &str, base_cwd: &str) -> Option<PathBuf> {
    let mut s = src.trim();
    if let Some(inner) = s.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
        s = inner.trim();
    }
    if s.is_empty() || s.starts_with('#') {
        return None;
    }

    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
        || lower.starts_with("javascript:")
    {
        return None;
    }

    if lower.starts_with("file://") {
        let rest = &s["file://".len()..];
        let rest = rest
            .strip_prefix("localhost")
            .filter(|r| r.starts_with('/'))
            .unwrap_or(rest);
        let no_frag = rest.split(['#', '?']).next().unwrap_or(rest);
        let decoded = percent_decode(no_frag);
        if decoded.is_empty() {
            return None;
        }
        // `file:///C:/…`: the last slash is none of the path's.
        let decoded = match decoded.strip_prefix('/') {
            Some(path) if cfg!(windows) && path.as_bytes().get(1) == Some(&b':') => path,
            _ => &decoded,
        };
        return Some(lexical_normalize(Path::new(decoded)));
    }

    // Reject any other URI scheme like ftp:// or vscode://.
    if s.contains("://") {
        return None;
    }

    let candidate = if s == "~" {
        crate::platform::home_dir()?
    } else if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        crate::platform::home_dir()?.join(rest)
    } else {
        let p = Path::new(s);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            let base = expand_base_cwd(base_cwd);
            if base.as_os_str().is_empty() {
                p.to_path_buf()
            } else {
                base.join(p)
            }
        }
    };

    Some(lexical_normalize(&candidate))
}

fn expand_base_cwd(base_cwd: &str) -> PathBuf {
    let b = base_cwd.trim();
    if b.is_empty() {
        return PathBuf::new();
    }
    if b == "~" {
        return crate::platform::home_dir().unwrap_or_else(|| PathBuf::from(b));
    }
    if let Some(rest) = b.strip_prefix("~/").or_else(|| b.strip_prefix("~\\"))
        && let Some(home) = crate::platform::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(b)
}

pub(crate) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    let mut rooted = false;
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => {
                rooted = true;
                out.push(comp.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !rooted {
                    out.push("..");
                }
            }
            Component::Normal(c) => out.push(c),
        }
    }
    out
}

/// Extracts local deliverable file cards referenced via markdown document links
/// (`[name](path.pdf)`) or `Sent <path> to the user` output lines.
pub fn extract_file_cards(text: &str, base_cwd: &str) -> Vec<FileCardRef> {
    let mut cards: Vec<FileCardRef> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    for cap in RE_MD_LINK.captures_iter(text) {
        // Skip inline markdown images `![alt](src)`.
        if cap.get(1).is_some() {
            continue;
        }
        let label = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("");
        let raw_target = cap.get(3).map(|m| m.as_str().trim()).unwrap_or("");
        // Strip optional markdown link title: `(path "title")`.
        let target = raw_target
            .split_once(" \"")
            .map(|(p, _)| p.trim())
            .unwrap_or(raw_target);

        let Some(resolved) = resolve_image_path(target, base_cwd) else {
            continue;
        };
        let ext = path_ext_lower(&resolved);
        if !FILE_CARD_EXTS.contains(&ext.as_str()) {
            continue;
        }
        if !seen.insert(resolved.clone()) {
            continue;
        }
        let name = if !label.is_empty() {
            label.to_string()
        } else {
            file_name_string(&resolved)
        };
        cards.push(FileCardRef {
            path: resolved,
            name,
            ext,
        });
    }

    for cap in RE_SENT_LINE.captures_iter(text) {
        let raw_path = cap.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        let cleaned = raw_path.trim_matches(|c| c == '`' || c == '"' || c == '\'');
        let Some(resolved) = resolve_image_path(cleaned, base_cwd) else {
            continue;
        };
        if !seen.insert(resolved.clone()) {
            continue;
        }
        let ext = path_ext_lower(&resolved);
        let name = file_name_string(&resolved);
        cards.push(FileCardRef {
            path: resolved,
            name,
            ext,
        });
    }

    cards
}

fn path_ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

fn file_name_string(path: &Path) -> String {
    path.file_name()
        .and_then(|s| s.to_str())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_openui_resolves_variables_and_nested_components() {
        let src = r#"
header = Heading("Build Status", 2)
m1 = Metric("Tests", 42, true, null)
badge = Badge("passing", "green")
row = Row([m1, badge])
root = Card("Karas CI", [header, row, Divider()])
"#;
        let node = parse_openui(src).expect("valid OpenUI");
        assert_eq!(node.kind, "Card");
        assert_eq!(node.args.len(), 2);
        assert_eq!(node.args[0], OpenUiValue::Str("Karas CI".to_string()));
        let OpenUiValue::List(children) = &node.args[1] else {
            panic!("expected list of children");
        };
        assert_eq!(children.len(), 3);
        let OpenUiValue::Node(row) = &children[1] else {
            panic!("expected Row node");
        };
        assert_eq!(row.kind, "Row");
    }

    #[test]
    fn parse_openui_rejects_disallowed_unsafe_components() {
        for unsafe_src in [
            r#"root = Script("alert(1)")"#,
            r#"root = Card("Hi", [Html("<b>x</b>")])"#,
            r#"root = Card("Hi", [Iframe("https://example.com")])"#,
            r#"root = UnknownWidget("nope")"#,
        ] {
            let err = parse_openui(unsafe_src).expect_err("must reject unsafe component");
            assert!(
                err.contains("disallowed OpenUI component"),
                "unexpected error: {err}"
            );
        }
    }

    #[test]
    fn parse_openui_detects_cycles_and_missing_root() {
        assert!(parse_openui("a = b\nb = a\nroot = a").is_err());
        assert!(parse_openui(r#"card = Card("No root", [])"#).is_err());
    }

    #[test]
    fn openui_submit_payload_round_trips_through_echo_parser() {
        let mut values = BTreeMap::new();
        values.insert("env".to_string(), serde_json::json!("production"));
        values.insert("confirm".to_string(), serde_json::json!(true));

        let payload = build_openui_submit_payload(
            "msg-42",
            7,
            Some("deploy-form"),
            "Deploy now",
            &values,
        );
        assert!(payload.starts_with("OpenUI {"));

        let parsed = parse_openui_echo(&payload).expect("should parse echo");
        assert_eq!(parsed.message_id, "msg-42");
        assert_eq!(parsed.block_line, 7);
        assert_eq!(parsed.form.as_deref(), Some("deploy-form"));
        assert_eq!(parsed.label, "Deploy now");
        assert_eq!(parsed.values, values);

        assert!(parse_openui_echo("normal user message").is_none());
        assert!(
            parse_openui_echo(r#"OpenUI {"type":"other","label":"x"}"#).is_none()
        );
    }

    #[test]
    fn resolve_image_path_handles_relative_file_tilde_and_rejects_urls() {
        // Relative path with parent traversal against base_cwd (even when nonexistent)
        let rel = resolve_image_path(
            "../../../var/folders/ab/cd/T/preview.png",
            "/Users/rinai/project",
        );
        assert_eq!(
            rel,
            Some(PathBuf::from("/var/folders/ab/cd/T/preview.png"))
        );

        // Extra `..` beyond root stays anchored at root
        let over = resolve_image_path("../../../../../tmp/shot.png", "/Users/rinai");
        assert_eq!(over, Some(PathBuf::from("/tmp/shot.png")));

        // file:// URL with percent-encoded spaces
        let file_url = resolve_image_path("file:///tmp/my%20images/fig%201.png#top", "/work");
        assert_eq!(
            file_url,
            Some(PathBuf::from("/tmp/my images/fig 1.png"))
        );

        // Absolute path with `.` and `..`
        let abs = resolve_image_path("/opt/app/./assets/../logo.webp", "/work");
        assert_eq!(abs, Some(PathBuf::from("/opt/app/logo.webp")));

        // Tilde path expands to home directory
        if let Some(home) = crate::platform::home_dir() {
            assert_eq!(
                resolve_image_path("~/Pictures/demo.png", "/work"),
                Some(home.join("Pictures/demo.png"))
            );
        }

        // Remote and data URLs must return None
        assert_eq!(resolve_image_path("https://example.com/a.png", "/work"), None);
        assert_eq!(resolve_image_path("http://example.com/a.png", "/work"), None);
        assert_eq!(resolve_image_path("data:image/png;base64,AAAA", "/work"), None);
    }

    #[test]
    fn extract_file_cards_detects_markdown_docs_and_sent_lines() {
        let text = "\
Here is the [Q4 Report](reports/q4.pdf) and an inline preview ![chart](reports/chart.png).
Also ignore source links like [main.rs](src/main.rs) and web [PDF](https://example.com/a.pdf).
✅ Sent /tmp/exports/summary.xlsx to the user: it shows in their Karas chat as a file they can open.
Sent ../out/deck.pptx to the user
";
        let cards = extract_file_cards(text, "/Users/rinai/project");
        assert_eq!(cards.len(), 3);

        assert_eq!(cards[0].path, PathBuf::from("/Users/rinai/project/reports/q4.pdf"));
        assert_eq!(cards[0].name, "Q4 Report");
        assert_eq!(cards[0].ext, "pdf");

        assert_eq!(cards[1].path, PathBuf::from("/tmp/exports/summary.xlsx"));
        assert_eq!(cards[1].name, "summary.xlsx");
        assert_eq!(cards[1].ext, "xlsx");

        assert_eq!(cards[2].path, PathBuf::from("/Users/rinai/out/deck.pptx"));
        assert_eq!(cards[2].name, "deck.pptx");
        assert_eq!(cards[2].ext, "pptx");
    }
}
