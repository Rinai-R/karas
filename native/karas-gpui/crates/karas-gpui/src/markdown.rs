//! Rich native GPUI Markdown renderer with OpenUI cards, syntect code blocks,
//! GFM tables, inline local images, and clickable file delivery cards.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;

use gpui::{
    App, AnyElement, Bounds, CursorStyle, Element, ElementId, FontStyle, FontWeight,
    GlobalElementId, HighlightStyle, Hitbox, HitboxBehavior, Hsla, ImageSource,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ObjectFit, Pixels, Rgba, SharedString, StrikethroughStyle, StyledText, SvgRenderer,
    TextLayout, UnderlineStyle, Window, div, fill, img, point, prelude::*, px, relative, size,
};
use karas_core::openui::{
    FileCardRef, extract_file_cards, parse_openui, resolve_image_path,
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle as SynFontStyle, ThemeSet};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

use crate::components::{svg_icon, word_range_at};
use crate::image_cache::load_local_file_image;
use crate::macos_chrome::open_external_path;
use crate::openui_view::{OpenUiRenderProps, render_openui_block};
use crate::rich_media::{
    LightboxItem, MathInlinePart, mermaid_to_svg, render_display_math_card,
    render_unified_diff_block, render_vector_diagram_card, split_inline_math,
};
use crate::theme::{KarasTheme, with_alpha};
const MONO_FONT: &str = "JetBrainsMono Nerd Font Mono";
const MAX_SYNTECT_BYTES: usize = 64 * 1024;
const MAX_DOC_CACHE_ENTRIES: usize = 512;
const MAX_SYNTECT_CACHE_ENTRIES: usize = 1024;

static SYNTAX_SET: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEME_SET: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);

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

static DOC_CACHE: LazyLock<Mutex<HashMap<(u64, u64, &'static str, bool), Arc<CachedMarkdownDoc>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static SYNTECT_CACHE: LazyLock<
    Mutex<HashMap<(u64, String, bool), Arc<Vec<(Range<usize>, HighlightStyle)>>>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn fast_hash_str(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn get_or_parse_doc(text: &str, cwd: &str, th: KarasTheme) -> Arc<CachedMarkdownDoc> {
    let key = (fast_hash_str(text), fast_hash_str(cwd), th.id, th.dark);
    if let Some(hit) = DOC_CACHE.lock().get(&key).cloned() {
        return hit;
    }
    let mut segments = Vec::new();
    for seg in split_openui_segments(text) {
        match seg {
            Segment::Markdown(md) => {
                if !md.trim().is_empty() {
                    segments.push(ParsedSegment::Blocks(parse_markdown_blocks(&md, th)));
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
    let file_cards = extract_file_cards(text, cwd);
    let doc = Arc::new(CachedMarkdownDoc {
        segments,
        file_cards,
    });
    let mut cache = DOC_CACHE.lock();
    if cache.len() >= MAX_DOC_CACHE_ENTRIES {
        cache.clear();
    }
    cache.insert(key, Arc::clone(&doc));
    doc
}

pub struct MarkdownRenderCtx<'a> {
    pub message_id: &'a str,
    pub cwd: &'a str,
    pub theme: KarasTheme,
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

pub fn render_markdown_message(text: &str, mctx: &MarkdownRenderCtx<'_>) -> AnyElement {
    let doc = get_or_parse_doc(text, mctx.cwd, mctx.theme);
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
                children.push(render_display_math_card(
                    latex,
                    mctx.theme,
                    mctx.font_size,
                    id_key,
                    mctx.on_copy_code.clone(),
                ));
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
        .gap(px(8.0))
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

#[derive(Clone)]
struct InlineImage {
    dest_url: String,
    alt: String,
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
            if let Some(last) = self.highlights.last_mut()
                && last.0.end == start
                && last.1 == hl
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

fn parse_markdown_blocks(input: &str, th: KarasTheme) -> Vec<Block> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(input, opts);

    let mut stack: Vec<Container> = vec![Container::Root(Vec::new())];
    let mut inline = InlineState::default();

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => stack.push(Container::Paragraph(InlineBuf::default())),
                Tag::Heading { level, .. } => stack.push(Container::Heading {
                    level: heading_level_u8(level),
                    content: InlineBuf::default(),
                }),
                Tag::BlockQuote(_) => stack.push(Container::BlockQuote(Vec::new())),
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split_whitespace()
                            .next()
                            .unwrap_or_default()
                            .to_string(),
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
                Tag::Item => stack.push(Container::ListItem {
                    task: None,
                    blocks: Vec::new(),
                    pending_inline: None,
                }),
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
                Tag::Link { dest_url, .. } => inline.links.push(dest_url.into_string()),
                Tag::Image { dest_url, .. } => {
                    inline.image = Some((dest_url.into_string(), String::new()));
                }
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
                        push_block(&mut stack, Block::CodeBlock { lang, code });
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
                            items.push(ListItem { task, blocks });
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
                        buf.images.push(InlineImage { dest_url, alt });
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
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
                    if text.contains('$') {
                        for part in split_inline_math(&text) {
                            match part {
                                MathInlinePart::Text(t) => {
                                    buf.push_styled(&t, hl, false, link.as_deref());
                                }
                                MathInlinePart::Math(m) => {
                                    let mut math_hl = hl.unwrap_or_default();
                                    math_hl.font_style = Some(FontStyle::Italic);
                                    math_hl.color = Some(th.primary);
                                    math_hl.background_color =
                                        Some(with_alpha(th.primary, if th.dark { 0.11 } else { 0.08 }));
                                    buf.push_styled(&format!(" {m} "), Some(math_hl), false, link.as_deref());
                                }
                            }
                        }
                    } else {
                        buf.push_styled(&text, hl, false, link.as_deref());
                    }
                }
            }
            Event::Code(code) => {
                if let Some((_, alt)) = &mut inline.image {
                    alt.push_str(&code);
                    continue;
                }
                if let Some(buf) = current_inline_mut(&mut stack) {
                    let hl = inline.current_highlight(th, true);
                    let link = inline.current_link().map(ToOwned::to_owned);
                    let padded = format!("\u{202F}{code}\u{202F}");
                    buf.push_styled(&padded, hl, true, link.as_deref());
                }
            }
            Event::SoftBreak => {
                if let Some((_, alt)) = &mut inline.image {
                    alt.push(' ');
                    continue;
                }
                if let Some(buf) = current_inline_mut(&mut stack) {
                    let hl = inline.current_highlight(th, false);
                    let link = inline.current_link().map(ToOwned::to_owned);
                    buf.push_styled(" ", hl, false, link.as_deref());
                }
            }
            Event::HardBreak => {
                if let Some(buf) = current_inline_mut(&mut stack) {
                    buf.push_styled("\n", None, false, None);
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
            Event::InlineHtml(html) | Event::Html(html) => {
                if let Some(buf) = current_inline_mut(&mut stack) {
                    buf.push_styled(&html, None, false, None);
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

thread_local! {
    static ACTIVE_CHAT_SELECTION: RefCell<Option<(SharedString, String)>> = const { RefCell::new(None) };
}

/// Returns the currently drag-selected text inside any Chat message (for global `Cmd+C`).
pub fn active_chat_selection_text() -> Option<String> {
    ACTIVE_CHAT_SELECTION.with(|slot| slot.borrow().as_ref().map(|(_, t)| t.clone()))
}

/// Clears any active text selection across Chat messages.
pub fn clear_chat_selection() {
    ACTIVE_CHAT_SELECTION.with(|slot| {
        *slot.borrow_mut() = None;
    });
}

fn set_active_chat_selection(key: SharedString, text: String) {
    ACTIVE_CHAT_SELECTION.with(|slot| {
        if text.is_empty() {
            if slot.borrow().as_ref().is_some_and(|(k, _)| k == &key) {
                *slot.borrow_mut() = None;
            }
        } else {
            *slot.borrow_mut() = Some((key, text));
        }
    });
}

fn is_active_chat_selection(key: &SharedString) -> bool {
    ACTIVE_CHAT_SELECTION.with(|slot| slot.borrow().as_ref().is_some_and(|(k, _)| k == key))
}

fn clamp_utf8_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[derive(Default)]
struct SelectableTextState {
    anchor: usize,
    head: usize,
    dragging: bool,
}

impl SelectableTextState {
    fn range(&self, len: usize) -> Range<usize> {
        let a = self.anchor.min(len);
        let b = self.head.min(len);
        a.min(b)..a.max(b)
    }
}

/// Native GPUI selectable rich text element supporting mouse drag selection,
/// double-click word selection (CJK + ASCII), triple-click paragraph selection,
/// I-beam / pointer cursors, and clickable links.
struct SelectableText {
    id: ElementId,
    key: SharedString,
    raw_text: SharedString,
    styled: StyledText,
    selection_bg: Hsla,
    links: Vec<(Range<usize>, String)>,
    cwd: String,
}

fn paint_selection_quads(
    layout: &TextLayout,
    range: Range<usize>,
    bounds: Bounds<Pixels>,
    bg: Hsla,
    window: &mut Window,
) {
    if range.is_empty() {
        return;
    }
    let lh = layout.line_height();
    let Some(start_pt) = layout.position_for_index(range.start) else {
        return;
    };
    let end_pt = layout
        .position_for_index(range.end)
        .unwrap_or_else(|| point(bounds.right(), bounds.bottom() - lh));

    let pad_y = px(1.0);
    let quad_h = (lh - pad_y * 2.0).max(px(4.0));
    if (start_pt.y - end_pt.y).abs() < lh * 0.5 {
        let x0 = start_pt.x.max(bounds.left());
        let x1 = end_pt.x.min(bounds.right());
        if x1 > x0 {
            window.paint_quad(fill(
                Bounds::new(point(x0, start_pt.y + pad_y), size(x1 - x0, quad_h)),
                bg,
            ));
        }
    } else {
        // First visual line: start_pt.x .. bounds.right()
        let x0 = start_pt.x.max(bounds.left());
        let r0 = bounds.right();
        if r0 > x0 {
            window.paint_quad(fill(
                Bounds::new(point(x0, start_pt.y + pad_y), size(r0 - x0, quad_h)),
                bg,
            ));
        }
        // Intermediate full wrapped lines
        let mut y = start_pt.y + lh;
        let full_w = bounds.size.width;
        while y + lh * 0.5 < end_pt.y {
            window.paint_quad(fill(
                Bounds::new(point(bounds.left(), y + pad_y), size(full_w, quad_h)),
                bg,
            ));
            y += lh;
        }
        // Final visual line: bounds.left() .. end_pt.x
        let x1 = end_pt.x.min(bounds.right());
        if x1 > bounds.left() {
            window.paint_quad(fill(
                Bounds::new(
                    point(bounds.left(), end_pt.y + pad_y),
                    size(x1 - bounds.left(), quad_h),
                ),
                bg,
            ));
        }
    }
}

impl Element for SelectableText {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let (layout_id, _) = self.styled.request_layout(None, None, window, cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled.prepaint(None, None, bounds, &mut (), window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(gid) = global_id else {
            self.styled.paint(None, None, bounds, &mut (), &mut (), window, cx);
            return;
        };
        let layout = self.styled.layout().clone();
        let raw = self.raw_text.clone();
        let key = self.key.clone();
        let sel_bg = self.selection_bg;
        let links = self.links.clone();
        let cwd = self.cwd.clone();

        // Fetch or allocate persistent Rc<RefCell<SelectableTextState>> during paint so
        // mouse callbacks mutate state directly without ever calling `with_element_state`.
        let active_here = is_active_chat_selection(&key);
        let state_rc = window.with_element_state::<Rc<RefCell<SelectableTextState>>, _>(gid, |st, _| {
            let rc = st.unwrap_or_else(|| Rc::new(RefCell::new(SelectableTextState::default())));
            {
                let mut state = rc.borrow_mut();
                if !active_here && !state.dragging {
                    state.anchor = 0;
                    state.head = 0;
                }
            }
            (Rc::clone(&rc), rc)
        });
        let sel_range = state_rc.borrow().range(raw.len());
        if !sel_range.is_empty() && active_here {
            paint_selection_quads(&layout, sel_range, bounds, sel_bg, window);
        }

        self.styled
            .paint(None, None, bounds, &mut (), &mut (), window, cx);

        // Set I-beam cursor (or pointing hand over clickable links).
        if hitbox.is_hovered(window) {
            let hover_pos = window.mouse_position();
            let over_link = if !links.is_empty() {
                layout
                    .index_for_position(hover_pos)
                    .ok()
                    .is_some_and(|ix| links.iter().any(|(r, _)| r.contains(&ix)))
            } else {
                false
            };
            window.set_cursor_style(
                if over_link {
                    CursorStyle::PointingHand
                } else {
                    CursorStyle::IBeam
                },
                hitbox,
            );
        }

        // Mouse down: start drag selection, double-click word, triple-click paragraph.
        let hb_down = hitbox.clone();
        let layout_down = layout.clone();
        let raw_down = raw.clone();
        let key_down = key.clone();
        let st_down = Rc::clone(&state_rc);
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase != gpui::DispatchPhase::Bubble || ev.button != MouseButton::Left {
                return;
            }
            if !hb_down.is_hovered(window) {
                return;
            }
            let raw_idx = match layout_down.index_for_position(ev.position) {
                Ok(i) | Err(i) => i,
            };
            let idx = clamp_utf8_boundary(&raw_down, raw_idx);
            let next_sel = {
                let mut state = st_down.borrow_mut();
                if ev.click_count >= 3 {
                    state.anchor = 0;
                    state.head = raw_down.len();
                    state.dragging = false;
                } else if ev.click_count == 2 {
                    let wr = word_range_at(&raw_down, idx);
                    state.anchor = wr.start;
                    state.head = wr.end;
                    state.dragging = false;
                } else {
                    state.anchor = idx;
                    state.head = idx;
                    state.dragging = true;
                }
                state.range(raw_down.len())
            };
            let picked = raw_down
                .get(next_sel)
                .unwrap_or("")
                .replace('\u{202F}', "");
            set_active_chat_selection(key_down.clone(), picked);
            cx.refresh_windows();
        });

        // Mouse move: extend active drag selection smoothly.
        let layout_move = layout.clone();
        let raw_move = raw.clone();
        let key_move = key.clone();
        let st_move = Rc::clone(&state_rc);
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _window, cx| {
            if phase != gpui::DispatchPhase::Bubble {
                return;
            }
            let updated = {
                let mut state = st_move.borrow_mut();
                if !state.dragging {
                    return;
                }
                if ev.pressed_button != Some(MouseButton::Left) {
                    state.dragging = false;
                    return;
                }
                let raw_idx = match layout_move.index_for_position(ev.position) {
                    Ok(i) | Err(i) => i,
                };
                let idx = clamp_utf8_boundary(&raw_move, raw_idx);
                if state.head != idx {
                    state.head = idx;
                    Some(state.range(raw_move.len()))
                } else {
                    None
                }
            };
            if let Some(range) = updated {
                let picked = raw_move
                    .get(range)
                    .unwrap_or("")
                    .replace('\u{202F}', "");
                set_active_chat_selection(key_move.clone(), picked);
                cx.refresh_windows();
            }
        });

        // Mouse up: finalize selection or follow clicked link if no drag occurred.
        let hb_up = hitbox.clone();
        let layout_up = layout;
        let st_up = state_rc;
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, _cx| {
            if phase != gpui::DispatchPhase::Bubble || ev.button != MouseButton::Left {
                return;
            }
            let was_click_only = {
                let mut state = st_up.borrow_mut();
                let pure_click = state.dragging && state.anchor == state.head;
                state.dragging = false;
                pure_click
            };
            if was_click_only && !links.is_empty() && hb_up.is_hovered(window) {
                if let Ok(ix) = layout_up.index_for_position(ev.position)
                    && let Some((_, url)) = links.iter().find(|(r, _)| r.contains(&ix))
                {
                    if let Some(local) = resolve_image_path(url, &cwd) {
                        open_external_path(&local.to_string_lossy());
                    } else {
                        open_external_path(url);
                    }
                }
            }
        });
    }
}

/// Renders selectable plain text (used for user bubbles so user prompts are drag-selectable too).
pub fn render_selectable_plain_text(
    key: impl Into<SharedString>,
    text: impl Into<SharedString>,
    th: KarasTheme,
) -> AnyElement {
    let key_s: SharedString = key.into();
    let text_s: SharedString = text.into();
    SelectableText {
        id: ElementId::Name(key_s.clone()),
        key: key_s,
        styled: StyledText::new(text_s.clone()),
        raw_text: text_s,
        selection_bg: with_alpha(th.primary, if th.dark { 0.32 } else { 0.24 }),
        links: Vec::new(),
        cwd: String::new(),
    }
    .into_any_element()
}

fn render_inline(
    buf: &InlineBuf,
    mctx: &MarkdownRenderCtx<'_>,
    id_counter: &mut usize,
) -> AnyElement {
    let mut parts: Vec<AnyElement> = Vec::new();

    if !buf.text.is_empty() {
        let idx = *id_counter;
        *id_counter += 1;
        let mut st = StyledText::new(buf.text.clone());
        if !buf.highlights.is_empty() {
            st = st.with_highlights(buf.highlights.clone());
        }
        if !buf.font_overrides.is_empty() {
            st = st.with_font_family_overrides(buf.font_overrides.clone());
        }
        let key = SharedString::from(format!("md-sel-{}-{}", mctx.message_id, idx));
        let sel_bg = with_alpha(mctx.theme.primary, if mctx.theme.dark { 0.32 } else { 0.24 });
        parts.push(
            SelectableText {
                id: ElementId::Name(key.clone()),
                key,
                raw_text: SharedString::from(buf.text.clone()),
                styled: st,
                selection_bg: sel_bg,
                links: buf.links.clone(),
                cwd: mctx.cwd.to_string(),
            }
            .into_any_element(),
        );
    }

    for image in &buf.images {
        parts.push(render_inline_image(image, mctx, id_counter));
    }

    if parts.len() == 1 {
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

    if let Some(path) = resolve_image_path(&image.dest_url, mctx.cwd) {
        let open_target = path.to_string_lossy().into_owned();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| open_target.clone());

        if let Some(cached) = load_local_file_image(&path) {
            const MAX_W: f32 = 560.0;
            const MAX_H: f32 = 420.0;
            let orig_w = cached.width as f32;
            let orig_h = cached.height as f32;
            let scale = (MAX_W / orig_w).min(MAX_H / orig_h).min(1.0);
            let disp_w = (orig_w * scale).max(24.0);
            let disp_h = (orig_h * scale).max(24.0);

            let caption = if !image.alt.trim().is_empty() && image.alt.trim() != file_name {
                format!("{} · {}", file_name, image.alt.trim())
            } else {
                file_name.clone()
            };
            let lb_item = LightboxItem {
                title: caption.clone(),
                render: cached.render.clone(),
                width: cached.width,
                height: cached.height,
                source_path: Some(open_target),
            };
            let on_lb = mctx.on_open_lightbox.clone();

            return div()
                .id(SharedString::from(format!(
                    "md-img-{}-{}",
                    mctx.message_id, idx
                )))
                .self_start()
                .max_w(px(MAX_W + 16.0))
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

        // Resolved local path but image could not be decoded / found: render clickable chip.
        let label = if !image.alt.trim().is_empty() {
            format!("{} ({})", image.alt.trim(), file_name)
        } else {
            file_name
        };
        return div()
            .id(SharedString::from(format!(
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
            .cursor_pointer()
            .on_click(move |_ev, _win, _cx| {
                open_external_path(&open_target);
            })
            .child(svg_icon("icons/file-text.svg", 12.0, th.muted_fg))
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
        .id(SharedString::from(format!(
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
                1 => (1.32, FontWeight::BOLD),
                2 => (1.18, FontWeight::SEMIBOLD),
                3 => (1.06, FontWeight::SEMIBOLD),
                _ => (1.0, FontWeight::SEMIBOLD),
            };
            div()
                .w_full()
                .min_w_0()
                .mt(px(if *level <= 2 { 4.0 } else { 2.0 }))
                .text_size(px(mctx.font_size * scale))
                .font_weight(weight)
                .line_height(relative(1.32))
                .text_color(th.fg)
                .child(render_inline(content, mctx, id_counter))
                .into_any_element()
        }
        Block::Paragraph(content) => div()
            .w_full()
            .min_w_0()
            .text_size(px(mctx.font_size))
            .line_height(relative(1.62))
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
                .gap(px(4.0))
                .pl(px(4.0));

            for (idx, item) in items.iter().enumerate() {
                let (marker, marker_color) = match item.task {
                    Some(true) => ("☑".to_string(), th.success),
                    Some(false) => ("☐".to_string(), th.muted_fg),
                    None => match start {
                        Some(n) => (format!("{}.", n + idx as u64), th.muted_fg),
                        None => ("•".to_string(), th.primary),
                    },
                };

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
                        .gap(px(8.0))
                        .child(
                            div()
                                .min_w(px(if start.is_some() { 20.0 } else { 14.0 }))
                                .flex_shrink_0()
                                .text_size(px(mctx.font_size))
                                .line_height(relative(1.62))
                                .text_color(if start.is_none() && item.task.is_none() {
                                    with_alpha(th.muted_fg, 0.72)
                                } else {
                                    marker_color
                                })
                                .child(marker),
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
        .flex_col();

    if !headers.is_empty() {
        let mut head = div()
            .w_full()
            .flex()
            .flex_row()
            .border_b_1()
            .border_color(with_alpha(th.border, 0.90));

        for c_idx in 0..col_count {
            let mut cell = div()
                .flex_1()
                .min_w_0()
                .px(px(10.0))
                .py(px(7.0))
                .text_size(px((mctx.font_size - 1.5).max(11.5)))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.muted_fg);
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
                .border_color(with_alpha(th.border, 0.45));
        }

        for c_idx in 0..col_count {
            let mut cell = div()
                .flex_1()
                .min_w_0()
                .px(px(10.0))
                .py(px(7.0))
                .text_size(px((mctx.font_size - 0.5).max(12.0)))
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

fn highlight_code_syntect(
    code: &str,
    lang: &str,
    dark: bool,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if code.is_empty() || code.len() > MAX_SYNTECT_BYTES {
        return Vec::new();
    }

    let ss = &*SYNTAX_SET;
    let ts = &*THEME_SET;
    let syntax = if lang.is_empty() {
        ss.find_syntax_plain_text()
    } else {
        ss.find_syntax_by_token(lang)
            .or_else(|| ss.find_syntax_by_extension(lang))
            .unwrap_or_else(|| ss.find_syntax_plain_text())
    };

    let theme_name = if dark {
        "base16-ocean.dark"
    } else {
        "InspiredGitHub"
    };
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
                    let color: Hsla = Rgba {
                        r: c.r as f32 / 255.0,
                        g: c.g as f32 / 255.0,
                        b: c.b as f32 / 255.0,
                        a: c.a as f32 / 255.0,
                    }
                    .into();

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

    if header_override.is_none() {
        if lang_low == "mermaid"
            && let Some(svg_src) = mermaid_to_svg(raw_code, th)
            && let Some(el) = render_vector_diagram_card(
                "mermaid",
                raw_code,
                &svg_src,
                th,
                &mctx.svg_renderer,
                id_key.clone(),
                mctx.on_copy_code.clone(),
                mctx.on_open_lightbox.clone(),
            )
        {
            return el;
        }
        if lang_low == "svg"
            && raw_code.contains("<svg")
            && let Some(el) = render_vector_diagram_card(
                "svg",
                raw_code,
                raw_code,
                th,
                &mctx.svg_renderer,
                id_key.clone(),
                mctx.on_copy_code.clone(),
                mctx.on_open_lightbox.clone(),
            )
        {
            return el;
        }
        if matches!(lang_low.as_str(), "diff" | "patch") {
            return render_unified_diff_block(
                raw_code,
                th,
                mctx.font_size,
                id_key,
                mctx.on_copy_code.clone(),
            );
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
                .id(SharedString::from(format!(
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
                .child("Copy"),
        );

    let highlights = highlight_code_syntect_cached(&display_code, lang, th.dark);
    let styled_code = if highlights.is_empty() {
        StyledText::new(display_code)
    } else {
        StyledText::new(display_code).with_highlights((*highlights).clone())
    };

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
                .text_size(px((mctx.font_size - 1.5).max(11.5)))
                .line_height(relative(1.48))
                .text_color(th.fg)
                .child(styled_code),
        )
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
                .id(SharedString::from(format!(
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

fn highlight_code_syntect_cached(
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

    #[test]
    fn markdown_doc_cache_reuses_parsed_blocks_across_renders() {
        let cfg = KarasConfig::default();
        let th = KarasTheme::resolve(&cfg, WindowAppearance::Dark);
        let md = "## Heading\n\nSome **bold** text and `code`.\n\n```rust\nlet a = 1;\n```\n";
        let doc1 = get_or_parse_doc(md, "/tmp", th);
        let doc2 = get_or_parse_doc(md, "/tmp", th);
        assert!(Arc::ptr_eq(&doc1, &doc2));
        assert_eq!(doc1.segments.len(), 1);
    }
}
