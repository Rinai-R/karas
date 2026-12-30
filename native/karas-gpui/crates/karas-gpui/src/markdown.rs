//! Rich native GPUI Markdown renderer with OpenUI cards, syntect code blocks,
//! GFM tables, inline local images, and clickable file delivery cards.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;

use gpui::{
    AnyElement, DefiniteLength, FontStyle, FontWeight, HighlightStyle, Hsla, ImageSource, ObjectFit, Rgba,
    SharedString, StrikethroughStyle, StyledText, SvgRenderer, UnderlineStyle, div, img,
    prelude::*, px, relative,
};
use karas_core::i18n::{Lang, tr};
use karas_core::openui::{
    FileCardRef, OpenUiNode, extract_file_cards, parse_openui, resolve_image_path,
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use syntect::easy::HighlightLines;
use syntect::highlighting::{
    Color, FontStyle as SynFontStyle, ScopeSelectors, StyleModifier, ThemeItem, ThemeSet,
};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

use crate::mark::Key;
use crate::chat_selection::{SelectableText, selectable_block, selectable_plain_text};
use crate::coloring::{colors_of, look_again};
use crate::components::svg_icon;
use crate::fade::FadingText;
use crate::image_cache::{load_data_url_image, load_local_file_image};
use crate::macos_chrome::open_external_path;
use crate::openui_view::{OpenUiRenderProps, render_openui_block};
use crate::rich_media::{
    LightboxItem, latex_to_unicode, looks_like_currency, mermaid_to_svg,
    render_display_math_card, render_unified_diff_block, render_vector_diagram_card,
};
use crate::theme::{KarasTheme, with_alpha};
pub(crate) const MONO_FONT: &str = "JetBrainsMono Nerd Font Mono";
const MAX_SYNTECT_BYTES: usize = 64 * 1024;
const MAX_DOC_CACHE_ENTRIES: usize = 512;
const MAX_SYNTECT_CACHE_ENTRIES: usize = 1024;

static SYNTAX_SET: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
/// From `assets/syntaxes`, by `build.rs`.
static OWN_SYNTAX_SET: LazyLock<SyntaxSet> = LazyLock::new(|| {
    let data = include_bytes!(concat!(env!("OUT_DIR"), "/syntaxes.packdump"));
    syntect::dumps::from_uncompressed_data(data).expect("build.rs made it")
});

const DARK_THEME: &str = "base16-ocean.dark";
const LIGHT_THEME: &str = "InspiredGitHub";
/// What names a type. The bundled themes give some of them the colour of text, numbers or strings.
const TYPES: [&str; 6] = [
    "support.type",
    "support.class",
    "entity.name.type",
    "entity.name.type.class",
    "entity.name.class",
    "entity.other.inherited-class",
];

static THEME_SET: LazyLock<ThemeSet> = LazyLock::new(|| {
    let mut set = ThemeSet::load_defaults();
    // Or whole lists in Markdown would be as red as a variable.
    let replaced: Vec<_> = ["markup.list"]
        .iter()
        .chain(&TYPES)
        .filter_map(|scope| syntect::parsing::Scope::new(scope).ok())
        .collect();
    for item in set.themes.values_mut().flat_map(|theme| &mut theme.scopes) {
        item.scope.selectors.retain(|s| !matches!(s.path.scopes[..], [one] if replaced.contains(&one)));
    }
    // Neither the properties of CSS nor `module` in JavaScript are types.
    let selectors = TYPES.map(|scope| match scope {
        "support.type" => format!("{scope} - support.type.property-name - support.type.object"),
        _ => scope.to_string(),
    });
    let scope: ScopeSelectors = selectors.join(",").parse().expect("the scopes are valid");
    for (name, (r, g, b)) in [(DARK_THEME, (0xeb, 0xcb, 0x8b)), (LIGHT_THEME, (0x9a, 0x67, 0x00))] {
        if let Some(theme) = set.themes.get_mut(name) {
            let foreground = Some(Color { r, g, b, a: 0xff });
            let style = StyleModifier { foreground, ..Default::default() };
            theme.scopes.push(ThemeItem { scope: scope.clone(), style });
        }
    }
    set
});

#[derive(Clone)]
enum ParsedSegment {
    Blocks(Vec<Block>),
    OpenUi { block_line: usize, code: String },
    DisplayMath(String),
}

#[derive(Clone)]
struct CachedMarkdownDoc {
    segments: Vec<ParsedSegment>,
    file_cards: Vec<FileCardRef>,
}

type DocKey = (u64, u64, &'static str, bool, bool);
static DOC_CACHE: LazyLock<Mutex<HashMap<DocKey, Arc<CachedMarkdownDoc>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static SYNTECT_CACHE: LazyLock<
    Mutex<HashMap<(u64, String, bool), Arc<Vec<(Range<usize>, HighlightStyle)>>>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn fast_hash_str(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn get_or_parse_doc(text: &str, cwd: &str, th: KarasTheme, letter: bool) -> Arc<CachedMarkdownDoc> {
    let key = (fast_hash_str(text), fast_hash_str(cwd), th.id, th.dark, letter);
    if let Some(hit) = DOC_CACHE.lock().get(&key).cloned() {
        return hit;
    }
    let doc = Arc::new(if letter { parse_letter(text, th) } else { parse_reply(text, cwd, th) });
    let mut cache = DOC_CACHE.lock();
    if cache.len() >= MAX_DOC_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert(key, Arc::clone(&doc));
    doc
}

fn parse_reply(text: &str, cwd: &str, th: KarasTheme) -> CachedMarkdownDoc {
    let mut segments = Vec::new();
    for seg in split_openui_segments(text) {
        match seg {
            Segment::Markdown(md) => {
                if !md.trim().is_empty() {
                    segments.push(ParsedSegment::Blocks(parse_markdown_blocks(&md, th, false)));
                }
            }
            Segment::OpenUi { block_line, code } => {
                segments.push(ParsedSegment::OpenUi { block_line, code });
            }
            Segment::DisplayMath(latex) => {
                segments.push(ParsedSegment::DisplayMath(latex));
            }
        }
    }
    CachedMarkdownDoc { segments, file_cards: extract_file_cards(text, cwd) }
}

/// It never has an OpenUI card, as what is filled in there is sent in the user's name. Nor does it
/// hand files to the user.
fn parse_letter(text: &str, th: KarasTheme) -> CachedMarkdownDoc {
    let mut blocks = parse_markdown_blocks(text, th, true);
    let is_plain = |block: &Block| match block {
        Block::Paragraph(buf) => {
            buf.highlights.is_empty() && buf.links.is_empty() && buf.images.is_empty()
        }
        _ => false,
    };
    if blocks.iter().all(is_plain) {
        // Without Markdown in it, it is best shown as it is.
        blocks = vec![Block::Paragraph(InlineBuf { text: text.to_string(), ..Default::default() })];
    }
    CachedMarkdownDoc { segments: vec![ParsedSegment::Blocks(blocks)], file_cards: Vec::new() }
}

/// What stands for a letter that is folded.
pub struct LetterStart {
    /// Its first line without marks, after the title if it begins with one.
    pub line: String,
    /// There is more to see than that.
    pub more: bool,
    /// How many pictures are in it.
    pub pictures: usize,
}

fn count_pictures(blocks: &[Block]) -> usize {
    let count = |block: &Block| match block {
        Block::Heading { content, .. } | Block::Paragraph(content) => content.images.len(),
        Block::BlockQuote(blocks) => count_pictures(blocks),
        Block::List { items, .. } => items.iter().map(|item| count_pictures(&item.blocks)).sum(),
        Block::Table { headers, rows } => {
            headers.iter().chain(rows.iter().flatten()).map(|cell| cell.images.len()).sum()
        }
        Block::CodeBlock { .. } | Block::Rule => 0,
    };
    blocks.iter().map(count).sum()
}

const LETTER_START_CHARS: usize = 200;

/// `th` has to be the theme the letter is drawn with.
pub fn letter_start(text: &str, cwd: &str, th: KarasTheme) -> LetterStart {
    let doc = get_or_parse_doc(text, cwd, th, true);
    let mut start = Start::default();
    let mut pictures = 0;
    for segment in &doc.segments {
        if let ParsedSegment::Blocks(blocks) = segment {
            start.read(blocks);
            pictures += count_pictures(blocks);
        }
    }
    let whole = match (start.title, start.line) {
        (Some(title), Some(line)) => {
            start.more = true;
            format!("{title} · {line}")
        }
        (title, line) => title.or(line).or(start.other).unwrap_or_default().to_string(),
    };
    // What is before and after code only makes room within a line.
    let whole = whole.replace('\u{202F}', "");
    let line: String = whole.chars().take(LETTER_START_CHARS).collect();
    LetterStart { more: start.more || line.len() < whole.len(), line, pictures }
}

#[derive(Default)]
struct Start<'a> {
    title: Option<&'a str>,
    line: Option<&'a str>,
    /// Something without words, or that needs more room, for when there is nothing else.
    other: Option<&'a str>,
    more: bool,
}

impl<'a> Start<'a> {
    fn read(&mut self, blocks: &'a [Block]) {
        for block in blocks {
            if self.line.is_some() {
                self.more = true;
                return;
            }
            match block {
                Block::Heading { content, .. } if self.title.is_none() && self.other.is_none() => {
                    self.more |= !content.links.is_empty() || !content.images.is_empty();
                    self.title = Some(content.text.trim()).filter(|title| !title.is_empty());
                }
                Block::Heading { content, .. } | Block::Paragraph(content) => self.read_text(content),
                Block::BlockQuote(blocks) => self.read(blocks),
                Block::List { items, .. } => {
                    for item in items {
                        self.more |= self.line.is_some();
                        self.read(&item.blocks);
                    }
                }
                Block::CodeBlock { code, .. } => {
                    self.more = true;
                    self.note(code.lines().map(str::trim).find(|line| !line.is_empty()));
                }
                Block::Table { headers, .. } => {
                    self.more = true;
                    self.note(headers.iter().map(|cell| cell.text.trim()).find(|cell| !cell.is_empty()));
                }
                Block::Rule => {}
            }
        }
    }

    fn read_text(&mut self, content: &'a InlineBuf) {
        // Only the letter itself has its links and pictures.
        self.more |= !content.links.is_empty() || !content.images.is_empty();
        self.note(content.images.first().map(|image| image.alt.trim()));
        for line in content.text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if self.line.is_some() {
                self.more = true;
                return;
            }
            self.more |= self.other.is_some();
            if line.contains(char::is_alphanumeric) {
                self.line = Some(line);
            } else {
                self.note(Some(line));
            }
        }
    }

    fn note(&mut self, other: Option<&'a str>) {
        self.other = self.other.or(other);
    }
}

/// How high the lines of a letter are, by its font size.
pub const LETTER_LINE: f32 = 1.54;

pub struct MarkdownRenderCtx<'a> {
    pub message_id: &'a str,
    pub cwd: &'a str,
    /// It is what another session sent, in a card. That may as well be a log or be full of paths, so
    /// what only looks like Markdown stays as it was written.
    pub letter: bool,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub font_size: f32,
    pub svg_renderer: SvgRenderer,
    pub openui_form_state: &'a HashMap<String, BTreeMap<String, serde_json::Value>>,
    pub submitted_openui: &'a HashSet<String>,
    pub on_openui_change: Arc<dyn Fn(String, String, serde_json::Value) + 'static>,
    pub on_openui_submit: Arc<
        dyn Fn(String, usize, Option<String>, String, BTreeMap<String, serde_json::Value>)
            + 'static,
    >,
    pub on_copy_code: Arc<dyn Fn(String) + 'static>,
    pub on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
}

impl MarkdownRenderCtx<'_> {
    fn line_height(&self) -> DefiniteLength {
        relative(if self.letter { LETTER_LINE } else { 1.62 })
    }
}

pub fn render_markdown_message(text: &str, mctx: &MarkdownRenderCtx<'_>) -> AnyElement {
    let doc = get_or_parse_doc(text, mctx.cwd, mctx.theme, mctx.letter);
    let mut children: Vec<AnyElement> = Vec::new();
    let mut id_counter: usize = 0;

    for segment in &doc.segments {
        match segment {
            ParsedSegment::Blocks(blocks) => {
                for block in blocks {
                    children.push(render_block(block, mctx, &mut id_counter, false));
                }
            }
            ParsedSegment::OpenUi { block_line, code } => {
                children.push(render_openui_segment(
                    *block_line,
                    code,
                    mctx,
                    &mut id_counter,
                ));
            }
            ParsedSegment::DisplayMath(latex) => {
                let id_key = format!("{}-m-{}", mctx.message_id, id_counter);
                id_counter += 1;
                let key = format!("md-sel-{id_key}");
                let card = render_display_math_card(
                    latex,
                    mctx.theme,
                    mctx.lang,
                    mctx.font_size,
                    &mctx.svg_renderer,
                    id_key,
                    mctx.on_copy_code.clone(),
                );
                let source = format!("$$\n{}\n$$", latex.trim());
                children.push(selectable_block(key, source, mctx.theme, card));
            }
        }
    }

    if !doc.file_cards.is_empty() {
        children.push(render_file_cards(&doc.file_cards, mctx));
    }

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(if mctx.letter { 10.0 } else { 8.0 }))
        .text_size(px(mctx.font_size))
        .text_color(mctx.theme.fg)
        .children(children)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// OpenUI fence splitting
// ---------------------------------------------------------------------------

enum Segment {
    Markdown(String),
    OpenUi { block_line: usize, code: String },
    DisplayMath(String),
}

fn fence_prefix(trimmed: &str) -> Option<(char, usize, &str)> {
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

fn is_closing_fence(trimmed: &str, ch: char, min_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn split_openui_segments(text: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut md_buf = String::new();

    let mut outer_fence: Option<(char, usize)> = None;
    let mut active_openui: Option<(usize, char, usize, String)> = None;
    let mut active_math: Option<String> = None;

    for (idx, raw_line) in text.split('\n').enumerate() {
        let line_no = idx + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();
        let trimmed_start = line.trim_start();

        if let Some(mut math_buf) = active_math.take() {
            if trimmed == "$$" {
                segments.push(Segment::DisplayMath(math_buf));
            } else {
                if !math_buf.is_empty() {
                    math_buf.push('\n');
                }
                math_buf.push_str(line);
                active_math = Some(math_buf);
            }
            continue;
        }

        if let Some((block_line, fch, flen, mut code)) = active_openui.take() {
            if is_closing_fence(trimmed_start, fch, flen) {
                segments.push(Segment::OpenUi { block_line, code });
            } else {
                if !code.is_empty() {
                    code.push('\n');
                }
                code.push_str(line);
                active_openui = Some((block_line, fch, flen, code));
            }
            continue;
        }

        if let Some((fch, flen)) = outer_fence {
            if !md_buf.is_empty() {
                md_buf.push('\n');
            }
            md_buf.push_str(line);
            if is_closing_fence(trimmed_start, fch, flen) {
                outer_fence = None;
            }
            continue;
        }

        if let Some((fch, flen, rest)) = fence_prefix(trimmed_start) {
            let lang = rest.split_whitespace().next().unwrap_or("");
            if fch == '`' && lang.eq_ignore_ascii_case("openui") {
                if !md_buf.is_empty() {
                    segments.push(Segment::Markdown(std::mem::take(&mut md_buf)));
                }
                active_openui = Some((line_no, fch, flen, String::new()));
                continue;
            }
            outer_fence = Some((fch, flen));
        } else if trimmed == "$$" {
            if !md_buf.is_empty() {
                segments.push(Segment::Markdown(std::mem::take(&mut md_buf)));
            }
            active_math = Some(String::new());
            continue;
        } else if trimmed.starts_with("$$") && trimmed.ends_with("$$") && trimmed.len() > 4 {
            if !md_buf.is_empty() {
                segments.push(Segment::Markdown(std::mem::take(&mut md_buf)));
            }
            let inner = trimmed[2..trimmed.len() - 2].trim().to_string();
            segments.push(Segment::DisplayMath(inner));
            continue;
        }

        if !md_buf.is_empty() {
            md_buf.push('\n');
        }
        md_buf.push_str(line);
    }

    if let Some(math_buf) = active_math {
        segments.push(Segment::DisplayMath(math_buf));
    }
    if let Some((block_line, _, _, code)) = active_openui {
        segments.push(Segment::OpenUi { block_line, code });
    }
    if !md_buf.is_empty() {
        segments.push(Segment::Markdown(md_buf));
    }

    segments
}

/// The cards in a message that can be drawn, each with the line its block starts at.
pub fn openui_cards(text: &str) -> Vec<(usize, OpenUiNode)> {
    let cards = split_openui_segments(text).into_iter().filter_map(|segment| match segment {
        Segment::OpenUi { block_line, code } => Some((block_line, parse_openui(&code).ok()?)),
        _ => None,
    });
    cards.collect()
}

fn render_openui_segment(
    block_line: usize,
    code: &str,
    mctx: &MarkdownRenderCtx<'_>,
    id_counter: &mut usize,
) -> AnyElement {
    match parse_openui(code) {
        Ok(node) => {
            let form_key = format!("{}:{}", mctx.message_id, block_line);
            let empty = BTreeMap::new();
            let values = mctx.openui_form_state.get(&form_key).unwrap_or(&empty);
            let submitted = mctx.submitted_openui.contains(&form_key);
            let props = OpenUiRenderProps {
                form_key,
                message_id: mctx.message_id.to_string(),
                block_line,
                theme: mctx.theme,
                lang: mctx.lang,
                values,
                submitted,
                on_change: mctx.on_openui_change.clone(),
                on_submit: mctx.on_openui_submit.clone(),
            };
            render_openui_block(&node, &props)
        }
        Err(err) => {
            let th = mctx.theme;
            let header_label = format!("openui · {err}");
            let fallback_el = render_code_block("openui", code, Some(&header_label), mctx, id_counter);
            div()
                .w_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(with_alpha(th.border, 0.7))
                .child(fallback_el)
                .into_any_element()
        }
    }
}

// ---------------------------------------------------------------------------
// Markdown AST parsing via pulldown-cmark 0.13
// ---------------------------------------------------------------------------

#[derive(Default, Clone)]
struct InlineImage {
    dest_url: String,
    alt: String,
    /// As an `<img>` asks for.
    width: Option<Extent>,
    height: Option<Extent>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Extent {
    Px(f32),
    /// Of the letters' size.
    Em(f32),
    /// Of the most a picture may take.
    Share(f32),
}

impl Extent {
    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.');
        let value = digits.parse::<f32>().ok().filter(|value| *value > 0.0)?;
        match &text[digits.len()..] {
            "" | "px" => Some(Self::Px(value)),
            "%" | "vw" | "vh" => Some(Self::Share(value / 100.0)),
            "em" | "rem" => Some(Self::Em(value)),
            "ch" => Some(Self::Em(value / 2.0)),
            _ => None,
        }
    }

    fn px(self, most: f32, font_size: f32) -> f32 {
        match self {
            Self::Px(value) => value,
            Self::Em(value) => value * font_size,
            Self::Share(share) => share * most,
        }
    }
}

/// How big a picture of this size shows.
fn shown_size(image: &InlineImage, (width, height): (f32, f32), font_size: f32) -> (f32, f32) {
    const MAX_W: f32 = 560.0;
    const MAX_H: f32 = 420.0;
    let asked_w = image.width.map(|w| w.px(MAX_W, font_size));
    let asked_h = image.height.map(|h| h.px(MAX_H, font_size));
    let (w, h) = match (asked_w, asked_h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * height / width),
        (None, Some(h)) => (h * width / height, h),
        (None, None) => (width, height),
    };
    let scale = (MAX_W / w).min(MAX_H / h).min(1.0);
    ((w * scale).max(24.0), (h * scale).max(24.0))
}

#[derive(Default, Clone)]
struct InlineBuf {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    font_overrides: Vec<(Range<usize>, SharedString)>,
    links: Vec<(Range<usize>, String)>,
    images: Vec<InlineImage>,
}

impl InlineBuf {
    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.images.is_empty()
    }

    fn push_styled(
        &mut self,
        chunk: &str,
        style: Option<HighlightStyle>,
        mono: bool,
        link_url: Option<&str>,
    ) {
        if chunk.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(chunk);
        let end = self.text.len();

        if let Some(hl) = style {
            // A font only applies to runs that are all within it.
            let after_mono = self.font_overrides.last().is_some_and(|last| last.0.end == start);
            if let Some(last) = self.highlights.last_mut()
                && last.0.end == start
                && last.1 == hl
                && after_mono == mono
            {
                last.0.end = end;
            } else {
                self.highlights.push((start..end, hl));
            }
        }

        if mono {
            let font = SharedString::new_static(MONO_FONT);
            if let Some(last) = self.font_overrides.last_mut()
                && last.0.end == start
            {
                last.0.end = end;
            } else {
                self.font_overrides.push((start..end, font));
            }
        }

        if let Some(url) = link_url {
            if let Some(last) = self.links.last_mut()
                && last.0.end == start
                && last.1 == url
            {
                last.0.end = end;
            } else {
                self.links.push((start..end, url.to_string()));
            }
        }
    }
}

#[derive(Clone)]
struct ListItem {
    task: Option<bool>,
    /// Its number as it was written, in a letter.
    number: Option<String>,
    blocks: Vec<Block>,
}

#[derive(Clone)]
enum Block {
    Heading {
        level: u8,
        content: InlineBuf,
    },
    Paragraph(InlineBuf),
    BlockQuote(Vec<Block>),
    CodeBlock {
        lang: String,
        code: String,
    },
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    Table {
        headers: Vec<InlineBuf>,
        rows: Vec<Vec<InlineBuf>>,
    },
    Rule,
}

enum Container {
    Root(Vec<Block>),
    BlockQuote(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    ListItem {
        task: Option<bool>,
        number: Option<String>,
        blocks: Vec<Block>,
        pending_inline: Option<InlineBuf>,
    },
    Paragraph(InlineBuf),
    Heading {
        level: u8,
        content: InlineBuf,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<InlineBuf>,
        rows: Vec<Vec<InlineBuf>>,
        current_row: Vec<InlineBuf>,
        current_cell: Option<InlineBuf>,
    },
}

#[derive(Default)]
struct InlineState {
    strong: usize,
    emphasis: usize,
    strikethrough: usize,
    links: Vec<String>,
    image: Option<(String, String)>,
}

impl InlineState {
    fn current_highlight(&self, th: KarasTheme, is_code: bool) -> Option<HighlightStyle> {
        let mut hl = HighlightStyle::default();
        let mut any = false;

        if self.strong > 0 {
            hl.font_weight = Some(FontWeight::BOLD);
            any = true;
        }
        if self.emphasis > 0 {
            hl.font_style = Some(FontStyle::Italic);
            any = true;
        }
        if self.strikethrough > 0 {
            hl.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.0),
                color: Some(th.muted_fg),
            });
            any = true;
        }
        if !self.links.is_empty() {
            hl.color = Some(th.primary);
            hl.underline = Some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(with_alpha(th.primary, 0.65)),
                wavy: false,
            });
            any = true;
        }
        if is_code {
            hl.background_color = Some(with_alpha(th.fg, if th.dark { 0.068 } else { 0.058 }));
            if self.links.is_empty() {
                hl.color = Some(with_alpha(th.fg, 0.92));
            }
            any = true;
        }
        if any { Some(hl) } else { None }
    }

    fn current_link(&self) -> Option<&str> {
        self.links.last().map(String::as_str)
    }
}

fn push_block(stack: &mut [Container], block: Block) {
    let Some(top) = stack.last_mut() else {
        return;
    };
    match top {
        Container::Root(blocks) | Container::BlockQuote(blocks) => blocks.push(block),
        Container::ListItem {
            blocks,
            pending_inline,
            ..
        } => {
            if let Some(buf) = pending_inline.take()
                && !buf.is_empty()
            {
                blocks.push(Block::Paragraph(buf));
            }
            blocks.push(block);
        }
        _ => {}
    }
}

fn current_inline_mut(stack: &mut [Container]) -> Option<&mut InlineBuf> {
    match stack.last_mut()? {
        Container::Paragraph(buf) | Container::Heading { content: buf, .. } => Some(buf),
        Container::Table { current_cell, .. } => current_cell.as_mut(),
        Container::ListItem { pending_inline, .. } => {
            Some(pending_inline.get_or_insert_with(InlineBuf::default))
        }
        _ => None,
    }
}

fn heading_level_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Marks where [`space_cjk_emphasis`] separated a `**` from its neighbour. Unicode
/// whitespace, which is what CommonMark looks for, and not something people type.
const EMPHASIS_GAP: char = '\u{205F}';

fn is_cjk_text(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}')
}

/// CommonMark ignores `**` between a letter and punctuation (`个**“主题”**`) because it
/// expects words to be separated by spaces, which Chinese and Japanese don't use. Adds
/// the space it wants outside each such pair; [`EMPHASIS_GAP`] is dropped again on output.
fn space_cjk_emphasis(input: &str) -> Cow<'_, str> {
    if !input.contains("**") {
        return Cow::Borrowed(input);
    }
    let is_punct = |c: char| !c.is_alphanumeric() && !c.is_whitespace();
    let mut gaps: Vec<usize> = Vec::new();
    let mut line_start = 0;
    let mut fenced = false;
    for line in input.split_inclusive('\n') {
        if fence_prefix(line.trim_start()).is_some() {
            fenced = !fenced;
        } else if !fenced {
            let mut open: Option<usize> = None;
            let mut code_ticks = 0;
            let mut i = 0;
            while i < line.len() {
                let rest = &line[i..];
                if rest.starts_with('`') {
                    let ticks = rest.len() - rest.trim_start_matches('`').len();
                    match code_ticks {
                        0 => code_ticks = ticks,
                        n if n == ticks => code_ticks = 0,
                        _ => {}
                    }
                    i += ticks;
                } else if code_ticks == 0 && rest.starts_with('\\') {
                    i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                } else if code_ticks == 0 && rest.starts_with("**") {
                    let stars = rest.len() - rest.trim_start_matches('*').len();
                    if stars == 2 {
                        match open.take() {
                            None => open = Some(i),
                            Some(start) => {
                                let before = line[..start].chars().next_back();
                                let first = line[start + 2..].chars().next();
                                let last = line[..i].chars().next_back();
                                let after = line[i + 2..].chars().next();
                                if before.is_some_and(is_cjk_text) && first.is_some_and(is_punct) {
                                    gaps.push(line_start + start);
                                }
                                if last.is_some_and(is_punct) && after.is_some_and(is_cjk_text) {
                                    gaps.push(line_start + i + 2);
                                }
                            }
                        }
                    }
                    i += stars;
                } else {
                    i += rest.chars().next().map_or(1, char::len_utf8);
                }
            }
        }
        line_start += line.len();
    }
    if gaps.is_empty() {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len() + gaps.len() * EMPHASIS_GAP.len_utf8());
    let mut from = 0;
    for gap in gaps {
        out.push_str(&input[from..gap]);
        out.push(EMPHASIS_GAP);
        from = gap;
    }
    out.push_str(&input[from..]);
    Cow::Owned(out)
}

fn is_line_break_tag(html: &str) -> bool {
    html.trim()
        .strip_prefix('<')
        .and_then(|t| t.strip_suffix('>'))
        .is_some_and(|t| t.trim_end_matches('/').trim().eq_ignore_ascii_case("br"))
}

/// Where [`keep_literal`] moves ASCII characters to. Nothing people type is there.
const LITERAL: u32 = 0x10_FE00;

/// Gives back what was written.
fn written(text: &str) -> Cow<'_, str> {
    let ascii = |c: char| u32::from(c).checked_sub(LITERAL).and_then(|c| u8::try_from(c).ok());
    if !text.contains(|c| ascii(c).is_some()) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.chars().map(|c| ascii(c).map_or(c, char::from)).collect())
}

/// Some `*` in a letter.
struct Stars {
    at: usize,
    len: usize,
    opens: bool,
    closes: bool,
}

impl Stars {
    /// `a/**` and `2*3*4` emphasize nothing. The phone has the same rules in `marks.ts`.
    fn read(input: &str, at: usize, len: usize) -> Self {
        let before = input[..at].chars().next_back().unwrap_or(' ');
        let after = input[at + len..].chars().next().unwrap_or(' ');
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let is_glob = len == 1 && (before == '.' || matches!(after, '/' | '.'));
        let is_quoted = matches!(before, '\'' | '"') && before == after;
        Self {
            at,
            len,
            opens: !after.is_whitespace()
                && !is_word(before)
                && !matches!(before, '/' | '\\')
                && !matches!(after, ',' | ';' | ':' | ')' | ']' | '}' | '|')
                && !is_glob
                && !is_quoted,
            closes: !before.is_whitespace() && before != '/' && !is_word(after) && after != '/',
        }
    }
}

/// The part of a line after the marks of the list items it begins.
fn after_list_marks(mut line: &str) -> &str {
    loop {
        let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let rest = if digits.len() < line.len() {
            digits.strip_prefix(['.', ')'])
        } else {
            line.strip_prefix(['-', '*', '+'])
        };
        match rest.filter(|rest| rest.starts_with([' ', '\t'])) {
            Some(rest) => line = rest.trim_start(),
            None => return line,
        }
    }
}

/// Moves what only looks like Markdown out of its way, to be put back by [`written`]: tags,
/// backslashes, `_` as in `__init__.py`, `*` as in `a/*.ts`, definitions of links, and lines below a
/// text that would make it a title.
fn keep_literal(input: &str) -> String {
    let mut moved: Vec<(usize, char)> = Vec::new();
    let mut stars: Vec<Stars> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let bytes = input.as_bytes();
    let keep = |moved: &mut Vec<(usize, char)>, at: usize| {
        moved.extend(char::from_u32(LITERAL + u32::from(bytes[at])).map(|c| (at, c)));
    };
    // Of those in one paragraph, only pairs mean something.
    let settle = |stars: &mut Vec<Stars>, moved: &mut Vec<(usize, char)>| {
        let mut open: Vec<usize> = Vec::new();
        let mut paired = vec![false; stars.len()];
        for (n, run) in stars.iter().enumerate() {
            let begun = open.iter().rposition(|&o| stars[o].len == run.len).filter(|_| run.closes);
            if let Some(begun) = begun {
                paired[open[begun]] = true;
                paired[n] = true;
                open.truncate(begun);
            } else if run.opens {
                open.push(n);
            }
        }
        for (run, _) in stars.drain(..).zip(paired).filter(|(_, paired)| !paired) {
            (run.at..run.at + run.len).for_each(|at| keep(moved, at));
        }
    };

    let mut end = 0;
    // Up to here it is a picture, which may go on over several lines.
    let mut embedded = 0;
    for line in input.split_inclusive('\n') {
        end += line.len();
        if end <= embedded {
            continue;
        }
        let is_indented = line.starts_with([' ', '\t']);
        let line = line.trim_start_matches([' ', '\t', '>']);
        if let Some((ch, len)) = fence {
            if is_closing_fence(line, ch, len) {
                fence = None;
            }
            continue;
        }
        let text = after_list_marks(line);
        if text.len() < line.len() || text.starts_with(['#', '|']) || text.trim().is_empty() {
            settle(&mut stars, &mut moved);
        }
        if let Some((ch, len, info)) = fence_prefix(text)
            && !(ch == '`' && info.contains('`'))
        {
            settle(&mut stars, &mut moved);
            fence = Some((ch, len));
            continue;
        }
        // Not other spaces, such as wide ones: a line that begins with one is text.
        let bare = line.trim_ascii_end();
        let only = |mark: char| !bare.is_empty() && bare.chars().all(|c| c == mark);
        let start = end - line.len();
        if only('=') {
            keep(&mut moved, start);
            continue;
        }
        if only('-') {
            let len = bare.len();
            if len < 3 {
                keep(&mut moved, start);
            } else {
                // A line of these is one below a text, too.
                moved.extend((start..start + len).map(|at| (at, '*')));
            }
            continue;
        }
        if bare.chars().all(|c| matches!(c, '*' | ' ')) && line.matches('*').count() > 2 {
            continue;
        }

        let mut at = end - text.len();
        if !is_indented && let Some(len) = embeds_alone(&input[at..]) {
            embedded = at + len;
            continue;
        }
        while at < end {
            let next = bytes[..end].get(at + 1).copied();
            let run = bytes[at..end].iter().take_while(|&&b| b == bytes[at]).count();
            at += match bytes[at] {
                b'`' => {
                    let after = &bytes[at + run..end];
                    let mut ends = after.chunk_by(|a, b| (*a == b'`') == (*b == b'`')).scan(0, |sum, part| {
                        *sum += part.len();
                        Some((*sum, part))
                    });
                    let close = ends.find(|(_, part)| part[0] == b'`' && part.len() == run);
                    run + close.map_or(0, |(len, _)| len)
                }
                b'\\' => match next {
                    Some(b'|') if text.starts_with('|') => 2,
                    Some(b) if b.is_ascii_punctuation() => {
                        keep(&mut moved, at);
                        keep(&mut moved, at + 1);
                        2
                    }
                    _ => {
                        keep(&mut moved, at);
                        1
                    }
                },
                b'<' => {
                    let link = input[at + 1..end].split_once('>').map(|(link, _)| link).filter(|link| {
                        (link.starts_with("https://") || link.starts_with("http://"))
                            && !link.contains(char::is_whitespace)
                    });
                    if link.is_none() {
                        keep(&mut moved, at);
                    }
                    1 + link.map_or(0, str::len)
                }
                b'&' | b'_' => {
                    keep(&mut moved, at);
                    1
                }
                b'~' => {
                    if run == 1 {
                        keep(&mut moved, at);
                    }
                    run
                }
                b']' if next == Some(b':') => {
                    keep(&mut moved, at + 1);
                    2
                }
                b'*' => {
                    stars.push(Stars::read(input, at, run));
                    run
                }
                _ => 1,
            };
        }
    }
    settle(&mut stars, &mut moved);

    moved.sort_by_key(|(at, _)| *at);
    let mut out = String::with_capacity(input.len() + moved.len() * 3);
    let mut from = 0;
    for (at, c) in moved {
        out.push_str(&input[from..at]);
        out.push(c);
        from = at + 1;
    }
    out.push_str(&input[from..]);
    out
}

/// How long the tags are that `text` starts with, if they embed something and nothing else is on
/// their lines. Among words, a tag in a letter is part of what it says or of a log.
fn embeds_alone(text: &str) -> Option<usize> {
    let mut rest = text;
    while !rest.is_empty() && !rest.starts_with(['\n', '\r']) {
        let TagRead::Embed(embed, len) = read_embed(rest) else { return None };
        rest = &rest[len..];
        let url = match embed {
            Embed::Image(image) => image.dest_url,
            Embed::Page { url, .. } => {
                rest = rest.strip_prefix("</iframe>").unwrap_or(rest);
                url
            }
        };
        if url.is_empty() {
            return None;
        }
        rest = rest.trim_start_matches([' ', '\t']);
    }
    Some(text.len() - rest.len()).filter(|len| *len > 0)
}

/// What a tag of HTML puts into a message.
enum Embed {
    Image(InlineImage),
    /// An `<iframe>`, which is only linked.
    Page { url: String, title: String },
}

enum TagRead {
    /// With how long the tag is.
    Embed(Embed, usize),
    /// The text ends within it.
    Unfinished,
    Other,
}

/// Reads the `<img>` or `<iframe>` that `html` starts with.
fn read_embed(html: &str) -> TagRead {
    let Some(inner) = html.strip_prefix('<') else { return TagRead::Other };
    let name = &inner[..inner.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(inner.len())];
    let is = |tag: &str| name.eq_ignore_ascii_case(tag);
    if !is("img") && !is("iframe") {
        let begun = !name.is_empty() && name.len() == inner.len();
        let begins = |tag: &str| tag.starts_with(&name.to_ascii_lowercase());
        return if begun && (begins("img") || begins("iframe")) { TagRead::Unfinished } else { TagRead::Other };
    }
    let mut rest = &inner[name.len()..];
    if !rest.is_empty() && !rest.starts_with(|c: char| c.is_whitespace() || "/>".contains(c)) {
        return TagRead::Other;
    }
    let mut said: HashMap<String, String> = HashMap::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return TagRead::Unfinished;
        }
        if let Some(after) = rest.strip_prefix('>') {
            let mut take = |key: &str| said.remove(key).unwrap_or_default();
            let (src, title) = (take("src").trim().to_string(), take("title"));
            let embed = if is("img") {
                let alt = Some(take("alt")).filter(|alt| !alt.is_empty()).unwrap_or(title);
                let [width, height] = ["width", "height"].map(|key| Extent::read(&take(key)));
                Embed::Image(InlineImage { dest_url: src, alt, width, height })
            } else {
                let title = Some(title).filter(|title| !title.trim().is_empty());
                Embed::Page { title: title.unwrap_or_else(|| src.clone()), url: src }
            };
            return TagRead::Embed(embed, html.len() - after.len());
        }
        let in_key = |c: char| c.is_ascii_alphanumeric() || "-_:.@".contains(c);
        let (key, after) = rest.split_at(rest.find(|c| !in_key(c)).unwrap_or(rest.len()));
        if key.is_empty() {
            return TagRead::Other;
        }
        rest = after;
        let mut value = "";
        if let Some(after) = rest.trim_start().strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| "\"'".contains(*c));
            let end = match quote {
                Some(quote) => after[1..].find(quote).map(|at| at + 1),
                None => after.find(|c: char| c.is_whitespace() || c == '>'),
            };
            let Some(end) = end else { return TagRead::Unfinished };
            let skip = usize::from(quote.is_some());
            (value, rest) = (&after[skip..end], &after[end + skip..]);
        }
        said.entry(key.to_ascii_lowercase()).or_insert_with(|| plain_html(value));
    }
}

/// An attribute's value without entities.
fn plain_html(value: &str) -> String {
    let marks = [("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
    marks.iter().fold(value.to_string(), |text, (entity, mark)| text.replace(entity, mark))
}

enum HtmlPart {
    Words(String),
    Embed(Embed),
}

/// What a block of HTML shows, without its other tags. `None` if it embeds nothing.
fn read_html_block(html: &str) -> Option<Vec<HtmlPart>> {
    let (mut parts, mut words, mut rest) = (Vec::new(), String::new(), html);
    let mut embeds = false;
    while let Some(at) = rest.find('<') {
        words.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        match read_embed(rest) {
            TagRead::Embed(embed, len) => {
                embeds = true;
                parts.push(HtmlPart::Words(std::mem::take(&mut words)));
                parts.push(HtmlPart::Embed(embed));
                rest = &rest[len..];
            }
            TagRead::Unfinished => rest = "",
            TagRead::Other => {
                let is_tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
                let end = rest.find('>').filter(|_| is_tag).map_or(1, |end| end + 1);
                match &rest[..end] {
                    "<" => words.push('<'),
                    tag if is_line_break_tag(tag) => words.push_str("  \n"),
                    _ => {}
                }
                rest = &rest[end..];
            }
        }
    }
    words.push_str(rest);
    parts.push(HtmlPart::Words(words));
    embeds.then_some(parts)
}

/// Where the text ends within a tag that would embed something, as it does while it is written.
fn unfinished_embed(input: &str, opts: Options) -> Option<usize> {
    let mut at = input.rfind("\n\n").map_or(0, |at| at + 2);
    while let Some(next) = input[at..].find('<') {
        let start = at + next;
        at = match read_embed(&input[start..]) {
            TagRead::Embed(_, len) => start + len,
            TagRead::Unfinished if !is_code(input, start, opts) => return Some(start),
            _ => start + 1,
        };
    }
    None
}

fn is_code(input: &str, at: usize, opts: Options) -> bool {
    Parser::new_ext(input, opts).into_offset_iter().any(|(event, range)| {
        matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))) && range.contains(&at)
    })
}

fn push_embed(buf: &mut InlineBuf, embed: Embed, th: KarasTheme) {
    match embed {
        Embed::Image(image) => buf.images.push(image),
        Embed::Page { url, title } => {
            let link = InlineState { links: vec![url], ..Default::default() };
            buf.push_styled(&title, link.current_highlight(th, false), false, link.current_link());
        }
    }
}

/// `letter` as in [`MarkdownRenderCtx`].
fn parse_markdown_blocks(input: &str, th: KarasTheme, letter: bool) -> Vec<Block> {
    let mut opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    // `$A/$B` is no formula.
    opts.set(Options::ENABLE_MATH, !letter);
    let input = if letter { Cow::Owned(keep_literal(input)) } else { Cow::Borrowed(input) };
    let input = space_cjk_emphasis(&input);
    // A letter comes whole.
    let unfinished = if letter { None } else { unfinished_embed(&input, opts) }.unwrap_or(usize::MAX);
    // Lines that are indented are a list, or part of a log.
    let mut indented = false;

    let mut stack: Vec<Container> = vec![Container::Root(Vec::new())];
    let mut inline = InlineState::default();
    let mut html = String::new();
    // Lines of a letter keep their indentation, but for what belongs to a list.
    let indent_after = |stack: &[Container], at: usize| {
        let rest = if letter && stack.len() == 2 { &input[at..] } else { "" };
        &rest[..rest.len() - rest.trim_start_matches([' ', '\t']).len()]
    };

    for (mut event, range) in Parser::new_ext(&input, opts).into_offset_iter() {
        if range.end > unfinished && !matches!(stack.last(), Some(Container::CodeBlock { .. })) {
            match &mut event {
                Event::Text(text) => {
                    let kept = text.get(..unfinished.saturating_sub(range.start)).unwrap_or_default();
                    *text = kept.to_string().into();
                }
                Event::Start(_) | Event::End(_) | Event::Html(_) => {}
                _ if range.start >= unfinished => continue,
                _ => {}
            }
        }
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => stack.push(Container::Paragraph(InlineBuf::default())),
                Tag::Heading { level, .. } => stack.push(Container::Heading {
                    level: heading_level_u8(level),
                    content: InlineBuf::default(),
                }),
                Tag::BlockQuote(_) => stack.push(Container::BlockQuote(Vec::new())),
                Tag::CodeBlock(kind) => {
                    indented = letter && matches!(kind, CodeBlockKind::Indented);
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            written(info.split_whitespace().next().unwrap_or_default()).into_owned()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    stack.push(Container::CodeBlock {
                        lang,
                        code: String::new(),
                    });
                }
                Tag::List(start) => {
                    if let Some(Container::ListItem {
                        blocks,
                        pending_inline,
                        ..
                    }) = stack.last_mut()
                        && let Some(buf) = pending_inline.take()
                        && !buf.is_empty()
                    {
                        blocks.push(Block::Paragraph(buf));
                    }
                    stack.push(Container::List {
                        start,
                        items: Vec::new(),
                    });
                }
                Tag::Item => {
                    let is_numbered =
                        matches!(stack.last(), Some(Container::List { start: Some(_), .. }));
                    let number = (letter && is_numbered)
                        .then(|| input[range.start..].split_whitespace().next())
                        .flatten();
                    stack.push(Container::ListItem {
                        task: None,
                        number: number.map(ToOwned::to_owned),
                        blocks: Vec::new(),
                        pending_inline: None,
                    });
                }
                Tag::Table(_) => stack.push(Container::Table {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    current_row: Vec::new(),
                    current_cell: None,
                }),
                Tag::TableHead => {
                    if let Some(Container::Table { current_row, .. }) = stack.last_mut() {
                        current_row.clear();
                    }
                }
                Tag::TableRow => {
                    if let Some(Container::Table { current_row, .. }) = stack.last_mut() {
                        current_row.clear();
                    }
                }
                Tag::TableCell => {
                    if let Some(Container::Table { current_cell, .. }) = stack.last_mut() {
                        *current_cell = Some(InlineBuf::default());
                    }
                }
                Tag::Strong => inline.strong += 1,
                Tag::Emphasis => inline.emphasis += 1,
                Tag::Strikethrough => inline.strikethrough += 1,
                Tag::Link { dest_url, .. } => inline.links.push(written(&dest_url).into_owned()),
                Tag::Image { dest_url, .. } => {
                    inline.image = Some((written(&dest_url).into_owned(), String::new()));
                }
                Tag::HtmlBlock => html.clear(),
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Paragraph => {
                    if let Some(Container::Paragraph(buf)) = stack.pop()
                        && !buf.is_empty()
                    {
                        push_block(&mut stack, Block::Paragraph(buf));
                    }
                }
                TagEnd::Heading(_) => {
                    if let Some(Container::Heading { level, content }) = stack.pop() {
                        push_block(&mut stack, Block::Heading { level, content });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    if let Some(Container::BlockQuote(blocks)) = stack.pop() {
                        push_block(&mut stack, Block::BlockQuote(blocks));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some(Container::CodeBlock { lang, code }) = stack.pop() {
                        let block = if indented {
                            let lines: Vec<_> = code.lines().map(|line| format!("    {line}")).collect();
                            Block::Paragraph(InlineBuf { text: lines.join("\n"), ..Default::default() })
                        } else {
                            Block::CodeBlock { lang, code }
                        };
                        push_block(&mut stack, block);
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Container::List { start, items }) = stack.pop() {
                        push_block(&mut stack, Block::List { start, items });
                    }
                }
                TagEnd::Item => {
                    if let Some(Container::ListItem {
                        task,
                        number,
                        mut blocks,
                        pending_inline,
                    }) = stack.pop()
                    {
                        if let Some(buf) = pending_inline
                            && !buf.is_empty()
                        {
                            blocks.push(Block::Paragraph(buf));
                        }
                        if let Some(Container::List { items, .. }) = stack.last_mut() {
                            items.push(ListItem { task, number, blocks });
                        }
                    }
                }
                TagEnd::Table => {
                    if let Some(Container::Table { headers, rows, .. }) = stack.pop() {
                        push_block(&mut stack, Block::Table { headers, rows });
                    }
                }
                TagEnd::TableHead => {
                    if let Some(Container::Table {
                        headers,
                        current_row,
                        ..
                    }) = stack.last_mut()
                    {
                        *headers = std::mem::take(current_row);
                    }
                }
                TagEnd::TableRow => {
                    if let Some(Container::Table {
                        rows, current_row, ..
                    }) = stack.last_mut()
                    {
                        rows.push(std::mem::take(current_row));
                    }
                }
                TagEnd::TableCell => {
                    if let Some(Container::Table {
                        current_row,
                        current_cell,
                        ..
                    }) = stack.last_mut()
                    {
                        current_row.push(current_cell.take().unwrap_or_default());
                    }
                }
                TagEnd::Strong => inline.strong = inline.strong.saturating_sub(1),
                TagEnd::Emphasis => inline.emphasis = inline.emphasis.saturating_sub(1),
                TagEnd::Strikethrough => {
                    inline.strikethrough = inline.strikethrough.saturating_sub(1);
                }
                TagEnd::Link => {
                    inline.links.pop();
                }
                TagEnd::Image => {
                    if let Some((dest_url, alt)) = inline.image.take()
                        && let Some(buf) = current_inline_mut(&mut stack)
                    {
                        buf.images.push(InlineImage { dest_url, alt, ..Default::default() });
                    }
                }
                TagEnd::HtmlBlock => match read_html_block(&html) {
                    Some(parts) => {
                        for part in parts {
                            match part {
                                // Meant as Markdown, though right below a tag it is none.
                                HtmlPart::Words(words) => {
                                    let words = written(&words);
                                    let words = match letter {
                                        true => words.trim_end().trim_start_matches(['\r', '\n']),
                                        false => words.trim(),
                                    };
                                    for block in parse_markdown_blocks(words, th, letter) {
                                        push_block(&mut stack, block);
                                    }
                                }
                                HtmlPart::Embed(embed) => {
                                    let mut buf = InlineBuf::default();
                                    push_embed(&mut buf, embed, th);
                                    push_block(&mut stack, Block::Paragraph(buf));
                                }
                            }
                        }
                    }
                    None if range.end > unfinished => {}
                    None => {
                        if let Some(buf) = current_inline_mut(&mut stack) {
                            buf.push_styled(&html, None, false, None);
                        }
                    }
                },
                _ => {}
            },
            Event::Text(text) => {
                let text = written(&text);
                if let Some((_, alt)) = &mut inline.image {
                    alt.push_str(&text);
                    continue;
                }
                if let Some(Container::CodeBlock { code, .. }) = stack.last_mut() {
                    code.push_str(&text);
                    continue;
                }
                if let Some(buf) = current_inline_mut(&mut stack) {
                    let hl = inline.current_highlight(th, false);
                    let link = inline.current_link().map(ToOwned::to_owned);
                    let text = text.replace(EMPHASIS_GAP, "");
                    buf.push_styled(&text, hl, false, link.as_deref());
                }
            }
            Event::InlineMath(src) | Event::DisplayMath(src) => {
                if let Some((_, alt)) = &mut inline.image {
                    alt.push_str(&src);
                    continue;
                }
                if let Some(buf) = current_inline_mut(&mut stack) {
                    let hl = inline.current_highlight(th, false);
                    let link = inline.current_link().map(ToOwned::to_owned);
                    if looks_like_currency(&src) {
                        buf.push_styled(&format!("${src}$"), hl, false, link.as_deref());
                    } else {
                        let mut math_hl = hl.unwrap_or_default();
                        math_hl.font_style = Some(FontStyle::Italic);
                        math_hl.color = Some(th.primary);
                        math_hl.background_color =
                            Some(with_alpha(th.primary, if th.dark { 0.11 } else { 0.08 }));
                        let text = format!(" {} ", latex_to_unicode(&src));
                        buf.push_styled(&text, Some(math_hl), false, link.as_deref());
                    }
                }
            }
            Event::Code(code) => {
                let code = written(&code);
                if let Some((_, alt)) = &mut inline.image {
                    alt.push_str(&code);
                    continue;
                }
                if let Some(buf) = current_inline_mut(&mut stack) {
                    let hl = inline.current_highlight(th, true);
                    let link = inline.current_link().map(ToOwned::to_owned);
                    // Room beside it, which would be as wide as a letter in the code's own font.
                    buf.push_styled("\u{202F}", hl, false, link.as_deref());
                    buf.push_styled(&code, hl, true, link.as_deref());
                    buf.push_styled("\u{202F}", hl, false, link.as_deref());
                }
            }
            Event::SoftBreak => {
                if let Some((_, alt)) = &mut inline.image {
                    alt.push(' ');
                    continue;
                }
                // The picture on the next line is shown below the text and leaves no empty line in it.
                if letter && embeds_alone(&input[range.end..]).is_some() {
                    continue;
                }
                let indent = indent_after(&stack, range.end);
                if let Some(buf) = current_inline_mut(&mut stack) {
                    let hl = inline.current_highlight(th, false);
                    let link = inline.current_link().map(ToOwned::to_owned);
                    buf.push_styled(if letter { "\n" } else { " " }, hl, false, link.as_deref());
                    buf.push_styled(indent, None, false, None);
                }
            }
            Event::HardBreak => {
                let indent = indent_after(&stack, range.end);
                if let Some(buf) = current_inline_mut(&mut stack) {
                    buf.push_styled("\n", None, false, None);
                    buf.push_styled(indent, None, false, None);
                }
            }
            Event::Rule => {
                push_block(&mut stack, Block::Rule);
            }
            Event::TaskListMarker(checked) => {
                if let Some(Container::ListItem { task, .. }) = stack.last_mut() {
                    *task = Some(checked);
                }
            }
            Event::Html(line) => html.push_str(&line),
            Event::InlineHtml(html) => {
                if let Some(buf) = current_inline_mut(&mut stack) {
                    match read_embed(&html) {
                        TagRead::Embed(embed, _) => push_embed(buf, embed, th),
                        _ if html.eq_ignore_ascii_case("</iframe>") => {}
                        _ if is_line_break_tag(&html) => buf.push_styled("\n", None, false, None),
                        _ => buf.push_styled(&html, None, false, None),
                    }
                }
            }
            _ => {}
        }
    }

    match stack.into_iter().next() {
        Some(Container::Root(blocks)) => blocks,
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// GPUI element rendering
// ---------------------------------------------------------------------------

fn render_inline(
    buf: &InlineBuf,
    mctx: &MarkdownRenderCtx<'_>,
    id_counter: &mut usize,
) -> AnyElement {
    let mut parts: Vec<AnyElement> = Vec::new();

    if !buf.text.is_empty() {
        let idx = *id_counter;
        *id_counter += 1;
        let text = SharedString::from(buf.text.clone());
        let mut st = StyledText::new(text.clone());
        if !buf.highlights.is_empty() {
            st = st.with_highlights(buf.highlights.clone());
        }
        if !buf.font_overrides.is_empty() {
            st = st.with_font_family_overrides(buf.font_overrides.clone());
        }
        let key = format!("md-sel-{}-{}", mctx.message_id, idx);
        parts.push(
            SelectableText::new(key, text, st, mctx.theme)
                .links(&buf.links, mctx.cwd)
                .into_any_element(),
        );
    }

    for image in &buf.images {
        let shown = render_inline_image(image, mctx, id_counter);
        parts.push(if mctx.letter {
            // So that it isn't cut through where the letter is folded.
            let key = format!("md-img-sel-{}-{}", mctx.message_id, id_counter);
            selectable_block(key, format!("![{}]({})", image.alt, image.dest_url), mctx.theme, shown)
        } else {
            shown
        });
    }

    // A picture on its own would be stretched to the whole width.
    if parts.len() == 1 && buf.images.is_empty() {
        parts.pop().unwrap()
    } else {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(parts)
            .into_any_element()
    }
}

fn render_inline_image(
    image: &InlineImage,
    mctx: &MarkdownRenderCtx<'_>,
    id_counter: &mut usize,
) -> AnyElement {
    let th = mctx.theme;
    let idx = *id_counter;
    *id_counter += 1;

    let lower = image.dest_url.get(..8).unwrap_or(&image.dest_url).to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        let path = resolve_image_path(&image.dest_url, mctx.cwd);
        let open_target = path.as_ref().map(|path| path.to_string_lossy().into_owned());
        let file_name = path
            .as_ref()
            .and_then(|path| path.file_name()?.to_str())
            .unwrap_or(tr(mctx.lang, "Image", "图片"))
            .to_string();
        let cached = match &path {
            Some(path) => load_local_file_image(path),
            None => load_data_url_image(&image.dest_url),
        };

        if let Some(cached) = cached {
            let (disp_w, disp_h) =
                shown_size(image, (cached.width as f32, cached.height as f32), mctx.font_size);

            let caption = if path.is_none() && !image.alt.trim().is_empty() {
                image.alt.trim().to_string()
            } else if !image.alt.trim().is_empty() && image.alt.trim() != file_name {
                format!("{} · {}", file_name, image.alt.trim())
            } else {
                file_name.clone()
            };
            let lb_item = LightboxItem {
                title: caption.clone(),
                render: cached.render.clone(),
                width: cached.width,
                height: cached.height,
                source_path: open_target,
            };
            let on_lb = mctx.on_open_lightbox.clone();

            return div()
                .key(SharedString::from(format!(
                    "md-img-{}-{}",
                    mctx.message_id, idx
                )))
                .self_start()
                .max_w_full()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .p(px(6.0))
                .rounded(px(10.0))
                .bg(th.card)
                .border_1()
                .border_color(th.border)
                .cursor_pointer()
                .hover(move |s| s.border_color(with_alpha(th.primary, 0.6)))
                .on_click(move |_ev, _win, _cx| {
                    on_lb(lb_item.clone());
                })
                .child(
                    img(ImageSource::Render(cached.render.clone()))
                        .w(px(disp_w))
                        .h(px(disp_h))
                        .object_fit(ObjectFit::Contain)
                        .rounded(px(6.0)),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .px(px(2.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(th.muted_fg)
                                .child(caption),
                        )
                        .child(svg_icon("icons/external-link.svg", 11.0, th.muted_fg)),
                )
                .into_any_element();
        }

        // Could not be decoded or found: render a chip that says so.
        let name = match image.alt.trim() {
            "" => file_name,
            alt if path.is_none() || alt == file_name => alt.to_string(),
            alt => format!("{alt} ({file_name})"),
        };
        let label = format!("{name} · {}", tr(mctx.lang, "can't be shown", "图片无法显示"));
        let label = selectable_plain_text(format!("md-sel-{}-{idx}", mctx.message_id), label, th);
        return div()
            .key(SharedString::from(format!(
                "md-img-missing-{}-{}",
                mctx.message_id, idx
            )))
            .self_start()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .px(px(9.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .bg(th.card)
            .border_1()
            .border_color(th.border)
            .text_size(px(12.0))
            .text_color(th.muted_fg)
            .when_some(open_target, |d, path| {
                d.cursor_pointer().on_click(move |_ev, _win, _cx| open_external_path(&path))
            })
            .child(svg_icon("icons/image.svg", 12.0, th.muted_fg))
            .child(label)
            .into_any_element();
    }

    // Remote image URL fallback chip
    let url = image.dest_url.clone();
    let label = if !image.alt.trim().is_empty() {
        image.alt.clone()
    } else {
        url.clone()
    };
    div()
        .key(SharedString::from(format!(
            "md-img-url-{}-{}",
            mctx.message_id, idx
        )))
        .self_start()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(9.0))
        .py(px(4.5))
        .rounded(px(7.0))
        .bg(th.card)
        .border_1()
        .border_color(th.border)
        .text_size(px(12.0))
        .text_color(th.primary)
        .cursor_pointer()
        .on_click(move |_ev, _win, _cx| {
            open_external_path(&url);
        })
        .child(svg_icon("icons/external-link.svg", 12.0, th.primary))
        .child(label)
        .into_any_element()
}

fn render_block(
    block: &Block,
    mctx: &MarkdownRenderCtx<'_>,
    id_counter: &mut usize,
    in_blockquote: bool,
) -> AnyElement {
    let th = mctx.theme;
    match block {
        Block::Heading { level, content } => {
            let (scale, weight) = match level {
                1 if mctx.letter => (1.286, FontWeight::SEMIBOLD),
                2 if mctx.letter => (1.143, FontWeight::SEMIBOLD),
                1 => (1.32, FontWeight::BOLD),
                2 => (1.18, FontWeight::SEMIBOLD),
                3 => (1.06, FontWeight::SEMIBOLD),
                _ => (1.0, FontWeight::SEMIBOLD),
            };
            let above = match level {
                // Nothing is above it yet.
                _ if mctx.letter && *id_counter == 0 => 0.0,
                _ if mctx.letter => 10.0,
                1 | 2 => 4.0,
                _ => 2.0,
            };
            div()
                .w_full()
                .min_w_0()
                .mt(px(above))
                .text_size(px(mctx.font_size * scale))
                .font_weight(weight)
                .line_height(relative(if mctx.letter { 1.25 } else { 1.32 }))
                .text_color(if mctx.letter { with_alpha(th.fg, 0.88) } else { th.fg })
                .child(render_inline(content, mctx, id_counter))
                .into_any_element()
        }
        Block::Paragraph(content) => div()
            .w_full()
            .min_w_0()
            .text_size(px(mctx.font_size))
            .line_height(mctx.line_height())
            .text_color(if in_blockquote {
                th.muted_fg
            } else {
                with_alpha(th.fg, 0.88)
            })
            .child(render_inline(content, mctx, id_counter))
            .into_any_element(),
        Block::BlockQuote(inner) => div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .pl(px(13.0))
            .py(px(2.0))
            .border_l(px(2.0))
            .border_color(with_alpha(th.muted_fg, 0.32))
            .text_color(th.muted_fg)
            .children(
                inner
                    .iter()
                    .map(|b| render_block(b, mctx, id_counter, true)),
            )
            .into_any_element(),
        Block::CodeBlock { lang, code } => {
            render_code_block(lang, code, None, mctx, id_counter)
        }
        Block::List { start, items } => {
            let mut list_el = div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0));
            let markers: Vec<_> = items
                .iter()
                .enumerate()
                .map(|(idx, item)| match item.task {
                    Some(true) => ("☑".to_string(), th.success),
                    Some(false) => ("☐".to_string(), th.muted_fg),
                    None if let Some(number) = &item.number => (number.clone(), th.muted_fg),
                    None => match start {
                        Some(n) => (format!("{}.", n + idx as u64), th.muted_fg),
                        None if in_blockquote => ("•".to_string(), th.muted_fg),
                        None => ("•".to_string(), with_alpha(th.fg, 0.88)),
                    },
                })
                .collect();
            // All of a list begin at the same place, also when some have more digits.
            let longest = markers.iter().map(|(marker, _)| marker.chars().count()).max().unwrap_or(1);
            let marker_width = mctx.font_size * (0.62 * longest as f32 - 0.2).max(1.08);

            for (item, (marker, marker_color)) in items.iter().zip(markers) {
                let scale = if marker == "•" { 1.4 } else { 1.0 };
                let item_body = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(
                        item.blocks
                            .iter()
                            .map(|b| render_block(b, mctx, id_counter, in_blockquote)),
                    );

                list_el = list_el.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(6.0))
                        .child(
                            div()
                                .min_w(px(marker_width))
                                .flex_shrink_0()
                                .flex()
                                .map(|d| if start.is_some() { d.justify_end() } else { d.justify_center() })
                                .text_size(px(mctx.font_size * scale))
                                .line_height(mctx.line_height().to_pixels(px(mctx.font_size).into(), px(0.0)))
                                .text_color(marker_color)
                                .child(FadingText(StyledText::new(marker))),
                        )
                        .child(item_body)
                );
            }
            list_el.into_any_element()
        }
        Block::Table { headers, rows } => render_table(headers, rows, mctx, id_counter),
        Block::Rule => div()
            .w_full()
            .h(px(1.0))
            .bg(th.border)
            .my(px(4.0))
            .into_any_element(),
    }
}

fn render_table(
    headers: &[InlineBuf],
    rows: &[Vec<InlineBuf>],
    mctx: &MarkdownRenderCtx<'_>,
    id_counter: &mut usize,
) -> AnyElement {
    let th = mctx.theme;
    let col_count = headers
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    if col_count == 0 {
        return div().into_any_element();
    }

    let mut table = div()
        .w_full()
        .min_w_0()
        .my(px(4.0))
        .flex()
        .flex_col()
        .rounded(px(9.0))
        .border_1()
        // A solid colour would be lost where something light is behind a translucent window.
        .border_color(with_alpha(th.fg, 0.13))
        .overflow_hidden();
    let text_size = px((mctx.font_size - 0.5).max(12.0));

    if !headers.is_empty() {
        let mut head = div()
            .w_full()
            .flex()
            .flex_row()
            .border_b_1()
            .border_color(with_alpha(th.fg, 0.13));

        for c_idx in 0..col_count {
            let mut cell = div()
                .flex_1()
                .min_w_0()
                .px(px(10.0))
                .py(px(7.0))
                .text_size(text_size)
                .line_height(relative(1.52))
                .font_weight(FontWeight::MEDIUM)
                .text_color(with_alpha(th.fg, 0.88));
            if let Some(buf) = headers.get(c_idx) {
                cell = cell.child(render_inline(buf, mctx, id_counter));
            }
            head = head.child(cell);
        }
        table = table.child(head);
    }

    for (r_idx, row) in rows.iter().enumerate() {
        let mut row_el = div().w_full().flex().flex_row();
        if r_idx > 0 {
            row_el = row_el
                .border_t_1()
                .border_color(with_alpha(th.fg, 0.07));
        }

        for c_idx in 0..col_count {
            let mut cell = div()
                .flex_1()
                .min_w_0()
                .px(px(10.0))
                .py(px(7.0))
                .text_size(text_size)
                .line_height(relative(1.52))
                .text_color(with_alpha(th.fg, 0.88));
            if let Some(buf) = row.get(c_idx) {
                cell = cell.child(render_inline(buf, mctx, id_counter));
            }
            row_el = row_el.child(cell);
        }
        table = table.child(row_el);
    }

    table.into_any_element()
}

/// The grammar for a language or the ending of a file. What has none is plain text.
fn grammar(lang: &str) -> (&'static SyntaxSet, &'static SyntaxReference) {
    let lang = match lang {
        "mts" | "cts" | "typescript" => "ts",
        // syntect's own JavaScript is from before `await` and knows no tags.
        "js" | "jsx" | "mjs" | "cjs" | "javascript" => "tsx",
        "jsonc" => "json",
        "zsh" => "sh",
        _ => lang,
    };
    if let Some(syntax) = OWN_SYNTAX_SET.find_syntax_by_extension(lang) {
        return (&OWN_SYNTAX_SET, syntax);
    }
    let known = SYNTAX_SET.find_syntax_by_token(lang).filter(|_| !lang.is_empty());
    (&SYNTAX_SET, known.unwrap_or_else(|| SYNTAX_SET.find_syntax_plain_text()))
}

pub(crate) fn highlight_code_syntect(
    code: &str,
    lang: &str,
    dark: bool,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if code.is_empty() || code.len() > MAX_SYNTECT_BYTES {
        return Vec::new();
    }

    let (ss, syntax) = grammar(&lang.to_ascii_lowercase());
    let ts = &*THEME_SET;
    let theme_name = if dark { DARK_THEME } else { LIGHT_THEME };
    let Some(syn_theme) = ts.themes.get(theme_name).or_else(|| ts.themes.values().next()) else {
        return Vec::new();
    };

    let mut highlighter = HighlightLines::new(syntax, syn_theme);
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut offset = 0usize;

    for line in LinesWithEndings::from(code) {
        match highlighter.highlight_line(line, ss) {
            Ok(ranges) => {
                for (style, slice) in ranges {
                    let len = slice.len();
                    if len == 0 {
                        continue;
                    }
                    let start = offset;
                    let end = (offset + len).min(code.len());
                    offset += len;

                    if start >= end || !code.is_char_boundary(start) || !code.is_char_boundary(end) {
                        continue;
                    }

                    let c = style.foreground;
                    let mut color: Hsla = Rgba {
                        r: c.r as f32 / 255.0,
                        g: c.g as f32 / 255.0,
                        b: c.b as f32 / 255.0,
                        a: c.a as f32 / 255.0,
                    }
                    .into();
                    // The bundled themes' comments are too faint, above all over a picture.
                    color.l = if dark { color.l.max(0.56) } else { color.l.min(0.46) };

                    let hl = HighlightStyle {
                        color: Some(color),
                        font_weight: if style.font_style.contains(SynFontStyle::BOLD) {
                            Some(FontWeight::BOLD)
                        } else {
                            None
                        },
                        font_style: if style.font_style.contains(SynFontStyle::ITALIC) {
                            Some(FontStyle::Italic)
                        } else {
                            None
                        },
                        ..Default::default()
                    };

                    if let Some(last) = highlights.last_mut()
                        && last.0.end == start
                        && last.1 == hl
                    {
                        last.0.end = end;
                    } else {
                        highlights.push((start..end, hl));
                    }
                }
            }
            Err(_) => {
                offset += line.len();
            }
        }
    }

    // The bundled themes colour a JSON key like any other string.
    if matches!(lang.to_ascii_lowercase().as_str(), "json" | "jsonc") {
        let key_color: Hsla = gpui::rgb(if dark { 0x8ab4f0 } else { 0x0b5fb5 }).into();
        for (range, style) in &mut highlights {
            let rest = &code[range.end..];
            let rest = rest.strip_prefix('"').unwrap_or(rest);
            if code[range.clone()].contains(char::is_alphanumeric)
                && rest.trim_start().starts_with(':')
            {
                style.color = Some(key_color);
            }
        }
    }

    highlights
}

fn render_code_block(
    lang: &str,
    raw_code: &str,
    header_override: Option<&str>,
    mctx: &MarkdownRenderCtx<'_>,
    id_counter: &mut usize,
) -> AnyElement {
    let th = mctx.theme;
    let idx = *id_counter;
    *id_counter += 1;
    let lang_low = lang.trim().to_ascii_lowercase();
    let id_key = format!("{}-{}", mctx.message_id, idx);
    let selectable = |block: AnyElement| {
        let source = raw_code.trim_end().to_string();
        selectable_block(format!("md-sel-{id_key}"), source, th, block)
    };

    if header_override.is_none() {
        if lang_low == "mermaid"
            && let Some(svg_src) = mermaid_to_svg(raw_code, th)
            && let Some(el) = render_vector_diagram_card(
                "mermaid",
                raw_code,
                &svg_src,
                th,
                mctx.lang,
                &mctx.svg_renderer,
                id_key.clone(),
                mctx.on_copy_code.clone(),
                mctx.on_open_lightbox.clone(),
            )
        {
            return selectable(el);
        }
        if lang_low == "svg"
            && raw_code.contains("<svg")
            && let Some(el) = render_vector_diagram_card(
                "svg",
                raw_code,
                raw_code,
                th,
                mctx.lang,
                &mctx.svg_renderer,
                id_key.clone(),
                mctx.on_copy_code.clone(),
                mctx.on_open_lightbox.clone(),
            )
        {
            return selectable(el);
        }
        if matches!(lang_low.as_str(), "diff" | "patch") {
            let block = render_unified_diff_block(
                raw_code,
                th,
                mctx.lang,
                mctx.font_size,
                id_key.clone(),
                mctx.on_copy_code.clone(),
            );
            return selectable(block);
        }
    }

    let normalized = raw_code.replace("\r\n", "\n");
    let display_code = normalized
        .strip_suffix('\n')
        .unwrap_or(&normalized)
        .to_string();
    let lang_label = header_override
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            if lang.trim().is_empty() {
                "text".to_string()
            } else {
                lang.trim().to_string()
            }
        });

    let copy_payload = display_code.clone();
    let on_copy = mctx.on_copy_code.clone();

    let header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(12.0))
        .py(px(6.0))
        .bg(with_alpha(th.muted, if th.dark { 0.55 } else { 0.72 }))
        .border_b_1()
        .border_color(th.code_border)
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(11.0))
                .text_color(th.muted_fg)
                .child(lang_label),
        )
        .child(
            div()
                .key(SharedString::from(format!(
                    "md-copy-{}-{}",
                    mctx.message_id, idx
                )))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .px(px(7.0))
                .py(px(2.5))
                .rounded(px(5.0))
                .text_size(px(11.0))
                .text_color(th.muted_fg)
                .cursor_pointer()
                .hover(move |s| s.bg(th.hover).text_color(th.fg))
                .on_click(move |_ev, _win, _cx| {
                    on_copy(copy_payload.clone());
                })
                .child(svg_icon("icons/copy.svg", 11.5, th.muted_fg))
                .child(tr(mctx.lang, "Copy", "复制")),
        );

    let display_code = SharedString::from(display_code);
    let (highlights, unfinished) = colors_of(&id_key, &display_code, &lang_low, th.dark);
    let mut styled_code = StyledText::new(display_code.clone());
    if !highlights.is_empty() {
        styled_code = styled_code.with_highlights((*highlights).clone());
    }

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .rounded(px(9.0))
        .bg(th.code_bg)
        .border_1()
        .border_color(th.code_border)
        .overflow_hidden()
        .child(header)
        .child(
            div()
                .w_full()
                .min_w_0()
                .p(px(12.0))
                .font_family(MONO_FONT)
                .text_size(px((mctx.font_size - 1.0).max(11.5)))
                .line_height(relative(1.625))
                .text_color(th.fg)
                .child(SelectableText::new(
                    format!("md-sel-{}-{}", mctx.message_id, idx),
                    display_code,
                    styled_code,
                    th,
                )),
        )
        .when(unfinished, |d| d.child(look_again()))
        .into_any_element()
}

fn file_ext_badge_color(ext: &str, th: KarasTheme) -> Hsla {
    match ext {
        "pdf" => th.danger,
        "xls" | "xlsx" | "csv" | "tsv" | "numbers" | "ods" => th.success,
        "ppt" | "pptx" | "key" | "odp" => th.amber,
        "zip" | "tar" | "gz" | "tgz" | "7z" | "rar" | "dmg" | "pkg" => th.warning,
        _ => th.primary,
    }
}

fn render_file_cards(cards: &[FileCardRef], mctx: &MarkdownRenderCtx<'_>) -> AnyElement {
    let th = mctx.theme;
    let mut row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(8.0))
        .mt(px(4.0));

    for (idx, card) in cards.iter().enumerate() {
        let open_path = card.path.to_string_lossy().into_owned();
        let ext_label = if card.ext.is_empty() {
            "FILE".to_string()
        } else {
            card.ext.to_ascii_uppercase()
        };
        let badge_col = file_ext_badge_color(&card.ext, th);

        row = row.child(
            div()
                .key(SharedString::from(format!(
                    "md-file-{}-{}",
                    mctx.message_id, idx
                )))
                .max_w(px(300.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(9.0))
                .bg(th.card)
                .border_1()
                .border_color(th.border)
                .cursor_pointer()
                .hover(move |s| s.bg(th.hover).border_color(with_alpha(th.primary, 0.55)))
                .on_click(move |_ev, _win, _cx| {
                    open_external_path(&open_path);
                })
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(with_alpha(badge_col, 0.16))
                        .border_1()
                        .border_color(with_alpha(badge_col, 0.35))
                        .font_family(MONO_FONT)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(badge_col)
                        .flex_shrink_0()
                        .child(ext_label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .child(card.name.clone()),
                )
                .child(svg_icon("icons/external-link.svg", 12.0, th.muted_fg)),
        );
    }

    row.into_any_element()
}

pub(crate) fn highlight_code_syntect_cached(
    code: &str,
    lang: &str,
    dark: bool,
) -> Arc<Vec<(Range<usize>, HighlightStyle)>> {
    let key = (fast_hash_str(code), lang.to_ascii_lowercase(), dark);
    if let Some(hit) = SYNTECT_CACHE.lock().get(&key).cloned() {
        return hit;
    }
    let computed = Arc::new(highlight_code_syntect(code, lang, dark));
    let mut cache = SYNTECT_CACHE.lock();
    if cache.len() >= MAX_SYNTECT_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert(key, Arc::clone(&computed));
    computed
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowAppearance;
    use karas_core::config::KarasConfig;

    #[test]
    fn syntect_cache_reuses_arc_and_separates_dark_vs_light() {
        let code = "pub fn hello(x: usize) -> usize { x + 1 }\n";
        let d1 = highlight_code_syntect_cached(code, "rust", true);
        let d2 = highlight_code_syntect_cached(code, "rust", true);
        assert!(Arc::ptr_eq(&d1, &d2), "second call should hit cache");
        assert!(!d1.is_empty());

        let l1 = highlight_code_syntect_cached(code, "rust", false);
        assert!(!Arc::ptr_eq(&d1, &l1), "light polarity must have distinct cache entry");
        assert!(!l1.is_empty());
    }

    /// The colour of every `word` in the code.
    fn colors(code: &str, lang: &str, dark: bool, word: &str) -> Vec<Hsla> {
        let marks = highlight_code_syntect(code, lang, dark);
        let color = |at: usize| {
            let mark = marks.iter().find(|(range, _)| range.contains(&at));
            mark.and_then(|(_, style)| style.color).unwrap_or_else(|| panic!("{word} has no colour"))
        };
        code.match_indices(word).map(|(at, _)| color(at)).collect()
    }

    #[test]
    fn each_kind_of_word_in_typescript_has_a_colour_of_its_own() {
        let code = "// note\nexport interface Stop<T extends string = string> { day: number }\n\
                    export async function load(path: string, more: { a: string } = { a: 'text' }) {\n\
                    \x20 const stops = (await read(path)) as Stop[]\n  return 720\n}\n";
        for dark in [true, false] {
            for lang in ["ts", "tsx"] {
                let one = |words: &[&str]| {
                    let all: Vec<_> = words.iter().flat_map(|w| colors(code, lang, dark, w)).collect();
                    assert!(all.iter().all(|color| *color == all[0]), "{lang} {dark} {words:?}: {all:?}");
                    all[0]
                };
                let kinds = [
                    one(&["export", "interface", "extends", "async", "function", "const", "await", " as ", "return"]
                        .map(str::trim)),
                    one(&["string", "number", "Stop"]),
                    one(&["text"]),
                    one(&["720"]),
                    one(&["note"]),
                    one(&["{"]),
                ];
                for (n, kind) in kinds.iter().enumerate() {
                    assert!(!kinds[..n].contains(kind), "{lang} {dark} {n}: {kinds:?}");
                }
            }
        }
    }

    #[test]
    fn javascript_is_read_with_its_newer_words_and_tags() {
        let code = "const a = await b\nconst el = <p className=\"x\">it's</p>\nconst c = /[`'\"]/.test(`a ${b} c`)\nconst d = 1\n";
        for lang in ["js", "jsx", "JavaScript"] {
            let words = colors(code, lang, true, "const");
            assert!(words.iter().chain(&colors(code, lang, true, "await")).all(|c| *c == words[0]), "{lang}");
        }
    }

    #[test]
    fn code_in_a_language_without_a_grammar_stays_plain() {
        let marks = highlight_code_syntect("let a: String = \"b\" // c\n", "swift", true);
        assert_eq!(marks.len(), 1, "{marks:?}");
    }

    #[test]
    fn markdown_doc_cache_reuses_parsed_blocks_across_renders() {
        let cfg = KarasConfig::default();
        let th = KarasTheme::resolve(&cfg, WindowAppearance::Dark);
        let md = "## Heading\n\nSome **bold** text and `code`.\n\n```rust\nlet a = 1;\n```\n";
        let doc1 = get_or_parse_doc(md, "/tmp", th, false);
        let doc2 = get_or_parse_doc(md, "/tmp", th, false);
        assert!(Arc::ptr_eq(&doc1, &doc2));
        assert_eq!(doc1.segments.len(), 1);
    }

    fn first_paragraph(md: &str) -> InlineBuf {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        parse_markdown_blocks(md, th, false)
            .into_iter()
            .find_map(|b| match b {
                Block::Paragraph(buf) => Some(buf),
                Block::Table { mut rows, .. } => Some(rows.remove(0).remove(0)),
                _ => None,
            })
            .expect("a paragraph")
    }

    #[test]
    fn bold_beside_cjk_text_and_punctuation_is_parsed() {
        for md in [
            "都在聊同一个**“潜在主题（数码硬件）”**。",
            "压缩到 k 个**“潜在语义主题维度”**（比如只留 2 个）",
            "这是**重点：**后面继续",
        ] {
            let buf = first_paragraph(md);
            assert_eq!(buf.text, md.replace("**", ""), "{md}");
            assert!(
                buf.highlights
                    .iter()
                    .any(|(_, h)| h.font_weight == Some(FontWeight::BOLD)),
                "{md}"
            );
        }
        // Code is never rewritten.
        assert!(first_paragraph("运行`a**“b”**c`即可").text.contains("a**“b”**c"));
    }

    fn letter(text: &str) -> Vec<Block> {
        parse_markdown_blocks(text, KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark), true)
    }

    /// The text of the only paragraph, and whether any of it is styled.
    fn letter_line(text: &str) -> (String, bool) {
        match &letter(text)[..] {
            [Block::Paragraph(buf)] => {
                (buf.text.clone(), !buf.highlights.is_empty() || !buf.links.is_empty())
            }
            blocks => panic!("{} blocks: {text}", blocks.len()),
        }
    }

    #[test]
    fn a_folded_letter_is_told_by_its_first_line() {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        for (text, line, more) in [
            ("Tests pass.", "Tests pass.", false),
            ("**Done**, see `src/__init__.py` and *.js", "Done, see src/__init__.py and *.js", false),
            ("👍", "👍", false),
            ("ok\nall 12 pass", "ok", true),
            ("# Goal\nAdd a **page**.\n\n- one", "Goal · Add a page.", true),
            ("# Goal", "Goal", false),
            ("- [ ] one\n- two", "one", true),
            ("- one", "one", false),
            ("> quoted", "quoted", false),
            ("See [the plan](https://a.b/c).", "See the plan.", true),
            ("```sh\n\ncd trip\n```", "cd trip", true),
            ("```sh\ncd trip\n```\nRun it.", "Run it.", true),
            ("| Page | State |\n| --- | --- |\n| a | b |", "Page", true),
            ("=====\nbuild ok", "build ok", true),
            ("", "", false),
        ] {
            let start = letter_start(text, "/", th);
            assert_eq!((start.line.as_str(), start.more), (line, more), "{text}");
        }
        let long = "字".repeat(LETTER_START_CHARS + 1);
        let start = letter_start(&long, "/", th);
        assert!(start.more && start.line.chars().count() == LETTER_START_CHARS);
    }

    #[test]
    fn code_within_a_line_keeps_its_font_beside_the_room_around_it() {
        let line = first_paragraph("Run `bun test` now.");
        let (font, _) = &line.font_overrides[0];
        assert_eq!(&line.text[font.clone()], "bun test");
        assert!(line.highlights.iter().any(|(run, _)| run == font), "{:?}", line.highlights);
    }

    // The phone's tests have the same cases, in `desk.test.ts`.
    #[test]
    fn what_only_looks_like_a_mark_in_a_letter_stays_as_it_was_written() {
        for text in [
            "one\n  two\n    at three (a.js:1)\n\ttab",
            "src/__init__.py _tmp_ /var/_cache_/x __name__",
            "src/**/foo/**/*.ts a/*.ts,b/*.ts *.js|*.ts|*.rs",
            "2*3*4 .*a.* count(*), sum(*) \"*\" or \"*\" f(*args, **kwargs)",
            r#"C:\_new\*.log \[x\] grep "a\|b" \\host"#,
            "make \\\n  --release",
            "<foo>\n<bar attr=\"1\">x</bar> Vec<std::string> <br> &lt; &amp; &nbsp;",
            "PATH=~/bin:~/x $A/$B",
            "\u{3000}---\n\u{3000}**",
            "Results\n=======\nok\n--\nbye",
            "[error]: timeout\n[INFO]: started",
            "see main.rs, README.md and a@b.co",
        ] {
            assert_eq!(letter_line(text), (text.to_string(), false));
        }
        let trace = letter("failed:\n\n    at one\n    at two");
        assert!(matches!(&trace[1], Block::Paragraph(buf) if buf.text == "    at one\n    at two"));
        assert!(matches!(letter("a\n---\nb")[..], [Block::Paragraph(_), Block::Rule, Block::Paragraph(_)]));
        let list = letter("2) a\n5) b");
        let Block::List { items, .. } = &list[0] else { panic!("no list") };
        let numbers: Vec<_> = items.iter().filter_map(|item| item.number.as_deref()).collect();
        assert_eq!(numbers, ["2)", "5)"]);
        // Nothing is taken for something else after code, whatever is in it.
        let code = "a\n---\n_b_ \\* <c> **d**";
        for (before, after) in [("```sh\n", "\n```"), ("- ```\n  ", "\n  ```"), ("~~~\n", "\n~~~")] {
            let blocks = letter(&format!("{before}{}{after}\n\n__init__.py", code.replace('\n', if before.starts_with('-') { "\n  " } else { "\n" })));
            let block = match &blocks[0] {
                Block::List { items, .. } => &items[0].blocks[0],
                block => block,
            };
            assert!(matches!(block, Block::CodeBlock { code: found, .. } if found.trim_end() == code), "{before}");
            assert!(matches!(&blocks[1], Block::Paragraph(buf) if buf.text == "__init__.py"), "{before}");
        }
    }

    /// The words and pictures of a message, without its code.
    fn shown(md: &str) -> (String, Vec<String>) {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        shown_in(&parse_markdown_blocks(md, th, false))
    }

    fn shown_in(blocks: &[Block]) -> (String, Vec<String>) {
        fn look(blocks: &[Block], words: &mut Vec<String>, pictures: &mut Vec<String>) {
            for block in blocks {
                match block {
                    Block::Paragraph(buf) | Block::Heading { content: buf, .. } => {
                        words.push(buf.text.trim().to_string());
                        pictures.extend(buf.images.iter().map(|image| image.dest_url.clone()));
                    }
                    Block::BlockQuote(inner) => look(inner, words, pictures),
                    Block::List { items, .. } => {
                        items.iter().for_each(|item| look(&item.blocks, words, pictures));
                    }
                    Block::CodeBlock { code, .. } => words.push(format!("code:{}", code.trim())),
                    _ => {}
                }
            }
        }
        let (mut words, mut pictures) = (Vec::new(), Vec::new());
        look(blocks, &mut words, &mut pictures);
        words.retain(|w| !w.is_empty());
        (words.join("|"), pictures)
    }

    #[test]
    fn a_letter_shows_pictures_that_stand_alone_and_keeps_other_tags() {
        let tag = "<img src=\"a_b/*c*.png?x=1&amp;y=2\" alt=\"_x_\">";
        let url = "a_b/*c*.png?x=1&y=2";
        for (text, words) in [
            (tag.to_string(), ""),
            (format!("Look:\n{tag}\nIt is __new__."), "Look:\nIt is __new__."),
            (format!("{tag}\n<foo> __new__\n  ok"), "<foo> __new__\n  ok"),
            (format!("- {tag}"), ""),
            ("Look:\n<img\n  src=\"a_b/*c*.png?x=1&y=2\"\n/>".to_string(), "Look:"),
            (format!("Look:\n\n![]({url})"), "Look:"),
        ] {
            let (found, pictures) = shown_in(&letter(&text));
            assert_eq!((found.as_str(), pictures), (words, vec![url.to_string()]), "{text}");
        }
        for text in [
            "warn: <img src=\"a.png\"> has no alt",
            "Set <img src=\"a.png\">",
            "found:\n  <img src=\"a.png\">\nin a.html",
            "<img alt=\"x\">",
            "<img src=\"a.png",
            "<p><img src=\"a.png\"></p>",
        ] {
            assert_eq!(shown_in(&letter(text)), (text.to_string(), vec![]));
        }
        let code = "<img src=\"a.png\">";
        assert_eq!(shown_in(&letter(&format!("```\n{code}\n```"))), (format!("code:{code}"), vec![]));
        let page = shown_in(&letter("<iframe src=\"https://a.b\" title=\"Demo\"></iframe>"));
        assert_eq!(page, ("Demo".to_string(), vec![]));
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        let start = letter_start(&format!("Look:\n\n- one\n\n{code}\n\n![](b.png)"), "/", th);
        assert_eq!((start.line.as_str(), start.more, start.pictures), ("Look:", true, 2));
        let start = letter_start(code, "/", th);
        assert_eq!((start.line.as_str(), start.more, start.pictures), ("", true, 1));
    }

    #[test]
    fn a_picture_never_shows_its_source_while_it_is_written() {
        for (before, tag) in [
            ("Look:\n\n", "<img src=\"a b.png\" alt='x > y' width=\"50%\">"),
            ("Look: ", "<img src=\"a.png\" alt=\"*a* <b `c`\" />"),
            ("- Look:\n\n  ", "<iframe\n  src=\"https://example.com\" title=\"Demo\">"),
            ("<p align=\"center\">Look:\n", "<img src=a.png>"),
        ] {
            let whole = format!("{before}{tag}");
            for end in before.len() + 2..whole.len() {
                let (words, pictures) = shown(&whole[..end]);
                assert!(["Look:", ""].contains(&words.as_str()), "{words:?} of {:?}", &whole[..end]);
                assert!(pictures.is_empty());
            }
            let (words, pictures) = shown(&whole);
            assert!(!words.contains('<') && (pictures.len() == 1 || words.contains("Demo")), "{words}");
        }
    }

    #[test]
    fn markdown_in_a_letter_is_read() {
        for text in [
            "**Do** it, **now**.",
            "加一个**“行程页”**，**不要**改",
            "**.env** and **/etc/hosts**",
            "(**a**)",
            "**two\nlines**",
        ] {
            assert_eq!(letter_line(text), (text.replace("**", ""), true));
        }
        assert_eq!(letter_line("[a_b](https://a.b/c_d)"), ("a_b".to_string(), true));
        assert_eq!(letter_line("<https://a.b/c_d>"), ("https://a.b/c_d".to_string(), true));
        assert_eq!(letter_line("~~a~~ *b*"), ("a b".to_string(), true));
        assert_eq!(letter_line(r"`C:\_a\`"), ("\u{202F}C:\\_a\\\u{202F}".to_string(), true));
        // Also right below a tag.
        assert!(matches!(&letter("<task>\n# Goal\n</task>")[1], Block::Heading { content, .. } if content.text == "Goal"));
        let table = letter("| a_b | c |\n| --- | --- |\n| x \\| y | <z> |");
        let Block::Table { rows, .. } = &table[0] else { panic!("no table") };
        assert_eq!([&rows[0][0].text, &rows[0][1].text], ["x | y", "<z>"]);
    }

    #[test]
    fn only_pictures_are_taken_for_pictures() {
        let words = |md: &str| shown(md).0.replace('\u{202F}', "");
        for md in [
            "Use `<img src=\"` for that.",
            "An <img tag, then. More of it.",
            "a <image> b",
            "1 < 2 and <i",
        ] {
            let expected = md.replace('`', "").replace(" and <i", " and");
            assert_eq!(words(md), expected);
        }
        let code = "<img src=\"a.png\">";
        assert_eq!(shown(&format!("```html\n{code}\n```")), (format!("code:{code}"), vec![]));
        assert_eq!(shown("```html\n<img src=\"a").0, "code:<img src=\"a");
        assert_eq!(shown(&format!("<!-- {code} -->")), (String::new(), vec![]));
        assert_eq!(shown(&format!("{code}\n**Below** it")), ("Below it".into(), vec!["a.png".into()]));
        assert_eq!(shown("| a |\n| --- |\n| b |\n\n<img alt=\"x\">").1, [""]);
    }

    #[test]
    fn br_breaks_the_line_and_math_survives_markdown_punctuation() {
        let cell = first_paragraph("| 类型 |\n| --- |\n| 静态词向量<br>（Word2Vec） |");
        assert_eq!(cell.text, "静态词向量\n（Word2Vec）");

        let math = first_paragraph("砍掉很小的 $\\sigma_{k+1}, \\dots$ 就是降维");
        assert!(!math.text.contains(['$', '\\']), "{}", math.text);
        assert!(math.text.contains('σ'), "{}", math.text);

        let price = first_paragraph("价格 $99 与 $199 不误判");
        assert_eq!(price.text, "价格 $99 与 $199 不误判");
    }
}
