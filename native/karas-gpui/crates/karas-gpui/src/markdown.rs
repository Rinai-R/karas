//! Rich native GPUI Markdown renderer with OpenUI cards, syntect code blocks,
//! GFM tables, inline local images, and clickable file delivery cards.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;

use gpui::{
    AnyElement, FontStyle, FontWeight, HighlightStyle, Hsla, ImageSource, ObjectFit, Rgba,
    SharedString, StrikethroughStyle, StyledText, SvgRenderer, UnderlineStyle, div, img,
    prelude::*, px, relative,
};
use karas_core::i18n::{Lang, tr};
use karas_core::openui::{
    FileCardRef, OpenUiNode, extract_file_cards, parse_openui, resolve_image_path,
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle as SynFontStyle, ThemeSet};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

use crate::mark::Key;
use crate::chat_selection::{SelectableText, selectable_block, selectable_plain_text};
use crate::components::svg_icon;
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
static THEME_SET: LazyLock<ThemeSet> = LazyLock::new(|| {
    let mut set = ThemeSet::load_defaults();
    // Or whole lists in Markdown would be as red as a variable.
    let list = syntect::parsing::Scope::new("markup.list").ok();
    for item in set.themes.values_mut().flat_map(|theme| &mut theme.scopes) {
        item.scope.selectors.retain(|s| list.is_none() || s.path.scopes.last().copied() != list);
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

fn parse_markdown_blocks(input: &str, th: KarasTheme) -> Vec<Block> {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH;
    let input = space_cjk_emphasis(input);
    let unfinished = unfinished_embed(&input, opts).unwrap_or(usize::MAX);

    let mut stack: Vec<Container> = vec![Container::Root(Vec::new())];
    let mut inline = InlineState::default();
    let mut html = String::new();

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
                        buf.images.push(InlineImage { dest_url, alt, ..Default::default() });
                    }
                }
                TagEnd::HtmlBlock => match read_html_block(&html) {
                    Some(parts) => {
                        for part in parts {
                            match part {
                                // Meant as Markdown, though right below a tag it is none.
                                HtmlPart::Words(words) => {
                                    for block in parse_markdown_blocks(words.trim(), th) {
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
        parts.push(render_inline_image(image, mctx, id_counter));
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

pub(crate) fn highlight_code_syntect(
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

    let highlights = highlight_code_syntect_cached(&display_code, lang, th.dark);
    let display_code = SharedString::from(display_code);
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
                .text_size(px((mctx.font_size - 1.5).max(11.5)))
                .line_height(relative(1.48))
                .text_color(th.fg)
                .child(SelectableText::new(
                    format!("md-sel-{}-{}", mctx.message_id, idx),
                    display_code,
                    styled_code,
                    th,
                )),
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

    fn first_paragraph(md: &str) -> InlineBuf {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        parse_markdown_blocks(md, th)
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

    /// The words and pictures of a message, without its code.
    fn shown(md: &str) -> (String, Vec<String>) {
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
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        let (mut words, mut pictures) = (Vec::new(), Vec::new());
        look(&parse_markdown_blocks(md, th), &mut words, &mut pictures);
        words.retain(|w| !w.is_empty());
        (words.join("|"), pictures)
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
