//! Reviews of what an agent changed, the way GitHub shows them: comments below the lines they are
//! about in the panel, the form that finishes and sends them, those sent before, and what a review
//! is in the conversation.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, AnyElement, CursorStyle, Div, Entity, FocusHandle, FontWeight, Hsla,
    MouseButton, PathBuilder, ScrollHandle, SharedString, Stateful, SvgRenderer, canvas, div, point,
    prelude::*, px,
};
use karas_core::review::review_drafts::{DraftComment, OpenComment, ReviewDraft, SentReview};
use karas_core::review::{Comment, Line, LineKind, LineRef, Review, Verdict, outdated_note};
use karas_core::system::i18n::{Lang, tr};

use crate::chat::open_state::{OpenState, resolve_open};
use crate::content::chat_selection::{Surface, selection_surface};
use crate::content::coloring::{SHORT_BYTES, aside, look_again};
use crate::content::markdown::{MarkdownRenderCtx, render_markdown_message};
use crate::content::rich_media::LightboxItem;
use crate::inspector::changes::{GitChange, Viewed};
use crate::inspector::files_panel::{
    CodeRow, FILE_HEAD_H, Gutter, RowKind, highlight_rows, icon_btn, selectable_rows,
};
use crate::platform::keys;
use crate::sidebar::topic_view::clock;
use crate::ui::components::{KarasTextInput, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{Reveal, come_and_go, rotating_chevron, slide_page_entrance, tooltip_view};
use crate::ui::theme::{KarasTheme, with_alpha};

/// Where something is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Comment,
    Opinion,
}

/// What can be done with reviews.
#[derive(Clone)]
pub enum ReviewAct {
    /// Writes about the selected code.
    Comment,
    /// Shows what is written the way it will look, or the field again.
    Preview(Field, bool),
    Add,
    Cancel,
    KeepWriting,
    Discard,
    /// These get the id of a comment.
    Edit(String),
    Delete(String),
    /// Marks a file as looked at, or not.
    View(PathBuf, bool),
    /// Opens or closes the form that sends the review.
    Finish(bool),
    Decide(Verdict),
    Submit,
    ShowHistory,
    /// Shows the sent review with this id.
    ShowSent(String),
    /// Forgets the sent review with this id, once it is asked for again.
    DeleteSent(String),
    /// Leaves the page with those sent before.
    Back,
    /// Goes to the code of one of the comments.
    GoTo(Arc<Review>, usize),
}

pub type OnReview = Arc<dyn Fn(ReviewAct) + 'static>;

/// Shown in place of the changes.
#[derive(Debug, Clone)]
pub enum ReviewPage {
    History,
    Sent {
        sent: Box<SentReview>,
        /// It is shown because the code of this comment can't be.
        missing: Option<usize>,
    },
}

/// Lines of a change that were gone to from a comment.
#[derive(Debug, Clone)]
pub struct Jump {
    pub path: PathBuf,
    pub rows: RangeInclusive<usize>,
    /// Counts them, so that going there again shows again.
    pub seq: usize,
    pub since: Instant,
}

/// The form that sends the review.
#[derive(Clone, Copy)]
pub enum Finish<'a> {
    Open,
    /// It fades out with what it had.
    Leaving(&'a ClosedForm),
}

/// What the form showed when it was closed.
pub struct ClosedForm {
    pub draft: ReviewDraft,
    /// A copy of its field.
    pub opinion: (Entity<KarasTextInput>, FocusHandle),
    pub trouble: Option<String>,
}

/// Shows what was written about code as Markdown.
#[derive(Clone)]
pub struct ReviewText {
    pub cwd: String,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub svg_renderer: SvgRenderer,
    pub on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
}

type Forms = HashMap<String, BTreeMap<String, serde_json::Value>>;

impl ReviewText {
    fn render(&self, key: &str, text: &str, font: f32) -> Div {
        // Nobody answers a form in a review.
        static FORMS: LazyLock<Forms> = LazyLock::new(HashMap::new);
        static SUBMITTED: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);
        let ctx = MarkdownRenderCtx {
            letter: false,
            message_id: key,
            cwd: &self.cwd,
            theme: self.theme,
            lang: self.lang,
            font_size: font,
            svg_renderer: self.svg_renderer.clone(),
            openui_form_state: &FORMS,
            submitted_openui: &SUBMITTED,
            on_openui_change: Arc::new(|_, _, _| {}),
            on_openui_submit: Arc::new(|_, _, _, _, _| {}),
            on_open_lightbox: self.on_open_lightbox.clone(),
            notes: None,
        };
        let content = render_markdown_message(&keep_lines(text), &ctx);
        div().w_full().min_w_0().text_size(px(font)).text_color(self.theme.fg).child(content)
    }
}

/// Markdown runs lines of a paragraph together, which isn't meant where they were typed as lines.
fn keep_lines(text: &str) -> String {
    let mut in_code = false;
    let lines = text.lines().map(|line| {
        let fence = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
        in_code ^= fence;
        let ends_paragraph = in_code || fence || line.trim().is_empty();
        if ends_paragraph { line.to_string() } else { format!("{line}  ") }
    });
    lines.collect::<Vec<_>>().join("\n")
}

pub struct ReviewProps<'a> {
    pub draft: &'a ReviewDraft,
    /// Comments that are folding away.
    pub gone: &'a [(DraftComment, Instant)],
    pub motion: &'a OpenState,
    /// The fields, with what has the keyboard for them while they are previewed.
    pub comment_input: (Entity<KarasTextInput>, FocusHandle),
    pub opinion_input: (Entity<KarasTextInput>, FocusHandle),
    pub previewed: Vec<Field>,
    pub text: ReviewText,
    /// What was written would be lost, so it is asked about.
    pub asks_to_discard: bool,
    pub finish: Option<Finish<'a>>,
    /// Why the review wasn't sent.
    pub trouble: Option<&'a str>,
    pub is_sending: bool,
    pub asks_to_delete: bool,
    /// Files that were looked at.
    pub viewed: Option<&'a Viewed>,
    /// Where code may still be that isn't in the change as it is shown, by file.
    pub beyond: &'a HashMap<PathBuf, Vec<Arc<Vec<CodeRow>>>>,
    /// Those of the open session, the latest first.
    pub history: Vec<&'a SentReview>,
    pub page: Option<&'a ReviewPage>,
    pub jump: Option<&'a Jump>,
    /// While it lasts, what is written or was gone to is kept in view.
    pub look: Rc<Cell<Look>>,
    pub on: OnReview,
}

/// What the line over the changes has.
pub struct Toolbar {
    /// Since when changes are shown, if that can be chosen.
    pub scope: Option<AnyElement>,
    pub viewed: usize,
    pub files: usize,
    pub can_finish: bool,
    pub is_narrow: bool,
}

/// The rows of a change as what comments are anchored to.
pub fn lines_of(rows: &[CodeRow]) -> Vec<Option<LineRef<'_>>> {
    let line = |row: &'_ CodeRow| -> Option<LineKind> {
        match row.kind {
            RowKind::Context => Some(LineKind::Context),
            RowKind::Added => Some(LineKind::Added),
            RowKind::Removed => Some(LineKind::Removed),
            RowKind::Gap => None,
        }
    };
    rows.iter()
        .map(|row| line(row).map(|kind| LineRef { kind, number: row.number, text: &row.text }))
        .collect()
}

pub fn box_key(id: &str) -> String {
    format!("review-box-{id}")
}

pub fn said_key(id: &str) -> String {
    format!("review-said-{id}")
}

struct Code {
    plain: Vec<CodeRow>,
    /// Set in the background, once it has its colours.
    coloured: OnceLock<Vec<CodeRow>>,
}

thread_local! {
    static CODE: RefCell<HashMap<(String, bool), Arc<Code>>> = RefCell::default();
}

/// The code of a comment. `key` names the comment, whose code may be another by now.
fn code_of(key: &str, lines: &[Line], file: &Path, dark: bool) -> Arc<Code> {
    let kind = |line: &Line| match line.kind {
        LineKind::Context => RowKind::Context,
        LineKind::Added => RowKind::Added,
        LineKind::Removed => RowKind::Removed,
    };
    let is_same = |rows: &[CodeRow]| {
        let same = |(row, line): (&CodeRow, &Line)| {
            row.kind == kind(line) && row.number == line.number && row.text == line.text
        };
        rows.len() == lines.len() && rows.iter().zip(lines).all(same)
    };
    let key = (key.to_string(), dark);
    let known = CODE.with_borrow(|cache| cache.get(&key).cloned());
    if let Some(code) = known.filter(|code| is_same(&code.plain)) {
        return code;
    }
    let row = |line: &Line| CodeRow::new(kind(line), line.number, &line.text);
    let code = Arc::new(Code { plain: lines.iter().map(row).collect(), coloured: OnceLock::new() });
    let is_short = lines.iter().map(|line| line.text.len() + 1).sum::<usize>() <= SHORT_BYTES;
    let (job, file) = (code.clone(), file.to_path_buf());
    aside(is_short, move || {
        let mut rows = job.plain.clone();
        highlight_rows(&mut rows, &file, dark);
        let _ = job.coloured.set(rows);
    });
    CODE.with_borrow_mut(|cache| {
        if cache.len() >= 200 {
            cache.clear();
        }
        cache.insert(key, code.clone());
    });
    code
}

fn code_box(key: &str, lines: &[Line], file: &Path, th: KarasTheme) -> Div {
    let code = code_of(key, lines, file, th.dark);
    let coloured = code.coloured.get();
    let rows = coloured.unwrap_or(&code.plain);
    let gutter = Gutter::of(rows, None, th);
    let rows = selectable_rows(format!("review-code-{key}"), rows, 11.0, gutter, th, |_, _, row| {
        row.into_any_element()
    });
    let code_box = div().w_full().min_w_0().overflow_hidden().child(rows);
    code_box.when(coloured.is_none(), |d| d.child(look_again()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Weight {
    Plain,
    /// What goes on with the review, in green.
    Main,
    Danger,
}

/// The green of what goes on, dark enough in either theme for the light text on it.
fn green(th: KarasTheme) -> (Hsla, Hsla) {
    if th.dark {
        (Hsla { s: th.success.s * 0.95, l: 0.33, ..th.success }, gpui::white())
    } else {
        (th.success, th.primary_fg)
    }
}

fn button(id: &'static str, label: impl IntoElement, weight: Weight, th: KarasTheme) -> Stateful<Div> {
    let button = div()
        .key(id)
        .flex_shrink_0()
        .h(px(28.0))
        .px(px(11.0))
        .rounded(px(6.0))
        .border_1()
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .whitespace_nowrap()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .active(|s| s.opacity(0.75));
    let button = match weight {
        Weight::Main => {
            let (ground, text) = green(th);
            let edge = with_alpha(text, 0.16);
            button.bg(ground).border_color(edge).text_color(text).hover(|s| s.opacity(0.9))
        }
        Weight::Plain | Weight::Danger => button
            .bg(with_alpha(th.fg, 0.05))
            .border_color(th.border)
            .text_color(if weight == Weight::Danger { th.danger } else { th.fg })
            .hover(move |s| s.bg(with_alpha(th.fg, 0.1))),
    };
    button.child(label)
}

/// The keys beside what a green button does.
fn main_label(label: &'static str) -> Div {
    let keys = div().text_size(px(10.5)).opacity(0.72).child(keys::on_mac_or_else("⌘↵", "Ctrl+Enter"));
    div().flex().items_center().gap(px(6.0)).child(label).child(keys)
}

/// A word in a frame, such as `Pending`.
fn tag(label: &'static str, color: Hsla) -> Div {
    div()
        .flex_shrink_0()
        .h(px(18.0))
        .px(px(7.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(with_alpha(color, 0.55))
        .flex()
        .items_center()
        .whitespace_nowrap()
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(label)
}

fn verdict_color(verdict: Verdict, th: KarasTheme) -> Hsla {
    match verdict {
        Verdict::Comment => th.muted_fg,
        Verdict::Approve => th.success,
        Verdict::Changes => th.danger,
    }
}

fn verdict_icon(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "icons/message-square.svg",
        Verdict::Approve => "icons/check-circle.svg",
        Verdict::Changes => "icons/file-diff.svg",
    }
}

/// A box with a thin frame, as each file and comment is in.
pub fn framed(th: KarasTheme) -> Div {
    div()
        .w_full()
        .min_w_0()
        .rounded(px(8.0))
        .border_1()
        .border_color(th.border)
        .flex()
        .flex_col()
        .overflow_hidden()
}

/// A ring that is green for `share` of the way round, from the top.
fn ring(share: f32, th: KarasTheme) -> Stateful<Div> {
    let paint = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            if share <= 0.0 {
                return;
            }
            let (middle, width) = (bounds.center(), px(2.0));
            let r = (bounds.size.width - width) / 2.0;
            let turn = share * std::f32::consts::TAU;
            let end = point(middle.x + r * turn.sin(), middle.y - r * turn.cos());
            let mut path = PathBuilder::stroke(width);
            path.move_to(point(middle.x, middle.y - r));
            path.arc_to(point(r, r), px(0.0), share > 0.5, true, end);
            if let Ok(path) = path.build() {
                window.paint_path(path, th.success);
            }
        },
    );
    let track = div().absolute().inset_0().rounded_full().border_2();
    div()
        .key("review-ring")
        .relative()
        .size(px(12.0))
        .flex_shrink_0()
        .child(track.border_color(with_alpha(th.muted_fg, 0.35)))
        .child(paint.absolute().inset_0())
}

/// The ground of what heads a [`framed`] box.
pub fn head_ground(th: KarasTheme) -> Hsla {
    with_alpha(th.fg, if th.dark { 0.045 } else { 0.035 })
}

/// How much longer something is kept in view.
#[derive(Clone, Copy, Default)]
pub struct Look {
    left: Duration,
    drawn: Option<Instant>,
}

impl Look {
    pub fn lasting(left: Duration) -> Self {
        Self { left, drawn: None }
    }

    /// Notes a frame, and says if it still lasts. A window that was stuck has shown nothing
    /// meanwhile, so a frame takes no more than a slow one does.
    fn goes_on(&mut self, now: Instant) -> bool {
        let took = self.drawn.replace(now).map_or(Duration::ZERO, |last| now - last);
        self.left = self.left.saturating_sub(took.min(Duration::from_millis(50)));
        !self.left.is_zero()
    }
}

/// Scrolls until all of what it is in shows, or puts that where it is read well if `is_far`.
fn keep_in_view(scroll: &ScrollHandle, look: Rc<Cell<Look>>, is_far: bool) -> impl IntoElement {
    let scroll = scroll.clone();
    canvas(
        move |bounds, window, _| {
            let mut now = look.get();
            let goes_on = now.goes_on(Instant::now());
            look.set(now);
            if !goes_on {
                return;
            }
            let (view, offset) = (scroll.bounds(), scroll.offset());
            let margin = px(12.0);
            let by = if is_far {
                bounds.top() - (view.top() + view.size.height * 0.3)
            } else if bounds.bottom() + margin > view.bottom() {
                // The top matters more if there isn't room for all, and the head of the file is over it.
                let above = view.top() + px(FILE_HEAD_H) + margin;
                (bounds.bottom() + margin - view.bottom()).min(bounds.top() - above)
            } else {
                px(0.0)
            };
            let y = (offset.y - by).clamp(-scroll.max_offset().y, px(0.0));
            if (y - offset.y).abs() > px(0.5) {
                scroll.set_offset(point(offset.x, y));
            }
            // What is above it may still be folding.
            window.request_animation_frame();
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// `Comment on lines +17 to +19`, if there are more than one.
fn lines_said(lines: &[Line], lang: Lang) -> Option<String> {
    let name = |line: &Line| {
        let side = if line.kind == LineKind::Removed { '-' } else { '+' };
        line.number.map(|number| format!("{side}{number}"))
    };
    let (first, last) = (lines.first().and_then(name)?, lines.last().and_then(name)?);
    (lines.len() > 1).then(|| match lang {
        Lang::Zh => format!("评论第 {first} 到 {last} 行"),
        _ => format!("Comment on lines {first} to {last}"),
    })
}

fn comment_count(count: usize, lang: Lang) -> String {
    match (lang, count) {
        (Lang::Zh, 0) => "没有评论".to_string(),
        (Lang::Zh, _) => format!("{count} 条评论"),
        (_, 0) => "No comments".to_string(),
        (_, 1) => "1 comment".to_string(),
        _ => format!("{count} comments"),
    }
}

/// A place for a comment below its lines.
#[derive(Clone, Copy)]
struct Slot<'a> {
    comment: &'a DraftComment,
    open: Option<&'a OpenComment>,
    is_gone: bool,
}

/// Where the code of a comment is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum At {
    /// These rows of the change.
    Rows(RangeInclusive<usize>),
    /// Still in the file, or removed from it, but not by what is shown.
    Beyond,
    Gone,
}

/// The comments on one change, by the last row of what they are about.
pub struct Placed<'a> {
    slots: Vec<(Slot<'a>, At)>,
    /// How many rows the change has.
    rows: usize,
    is_editable: bool,
}

/// What a field is in: tabs to write and to preview, and the field or how it will look.
struct Editor<'a> {
    field: Field,
    input: &'a (Entity<KarasTextInput>, FocusHandle),
    written: &'a str,
    height: f32,
}

impl<'a> ReviewProps<'a> {
    fn click(&self, act: ReviewAct) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        let on = self.on.clone();
        move |_, _, cx| {
            cx.stop_propagation();
            on(act.clone());
        }
    }

    fn slots(&self) -> impl Iterator<Item = Slot<'a>> {
        let open = self.draft.open.as_ref();
        let said = self.draft.comments.iter().map(move |comment| Slot {
            comment,
            open: open.filter(|open| open.comment.id == comment.id),
            is_gone: false,
        });
        let new = open.filter(|open| open.is_new);
        let new = new.map(|open| Slot { comment: &open.comment, open: Some(open), is_gone: false });
        let gone = self.gone.iter().map(|(comment, _)| Slot { comment, open: None, is_gone: true });
        said.chain(new).chain(gone)
    }

    /// How many comments there are on a file.
    pub fn count_on(&self, path: &Path) -> usize {
        self.draft.comments.iter().filter(|c| c.path == path).count()
    }

    pub fn is_viewed(&self, change: &GitChange) -> bool {
        let seen = self.viewed.and_then(|viewed| viewed.get(&change.path));
        seen.is_some_and(|seen| seen.0.iter().any(|seen| seen.from == change.from))
    }

    /// Where the code of a comment is: in this change, elsewhere in the file, or nowhere.
    fn find(&self, comment: &DraftComment, lines: &[Option<LineRef<'_>>]) -> At {
        if let Some(rows) = comment.anchor.find(lines) {
            return At::Rows(rows);
        }
        let beyond = self.beyond.get(&comment.path).into_iter().flatten();
        let is_there = beyond.into_iter().any(|rows| comment.anchor.find(&lines_of(rows)).is_some());
        if is_there { At::Beyond } else { At::Gone }
    }

    pub fn place(&self, path: &Path, rows: &[CodeRow], is_editable: bool) -> Placed<'a> {
        let slots: Vec<Slot> = self.slots().filter(|slot| slot.comment.path == path).collect();
        let lines = if slots.is_empty() { Vec::new() } else { lines_of(rows) };
        let find = |slot: Slot<'a>| (slot, self.find(slot.comment, &lines));
        Placed { slots: slots.into_iter().map(find).collect(), rows: rows.len(), is_editable }
    }

    /// Comments on files that aren't among the changes any more.
    pub fn elsewhere(&self, is_there: impl Fn(&Path) -> bool, is_editable: bool) -> Placed<'a> {
        let slots = self.slots().filter(|slot| !is_there(&slot.comment.path));
        Placed { slots: slots.map(|slot| (slot, self.find(slot.comment, &[]))).collect(), rows: 0, is_editable }
    }

    /// `goes_on`: there is code below it.
    fn slot(&self, slot: Slot<'a>, at: &At, goes_on: bool, scroll: &ScrollHandle, is_editable: bool, th: KarasTheme, lang: Lang) -> AnyElement {
        let id = &slot.comment.id;
        let (box_open, box_there) = resolve_open(self.motion, &box_key(id), slot.open.is_some());
        let is_said = !slot.is_gone && slot.open.is_none();
        let (said_open, said_there) = resolve_open(self.motion, &said_key(id), is_said);
        let at = if slot.is_gone { &At::Rows(0..=0) } else { at };
        let thread = |content: Div| {
            let card = framed(th).bg(th.card).max_w(px(720.0)).child(content);
            div()
                .px(px(10.0))
                .py(px(8.0))
                .border_t_1()
                .when(goes_on, |d| d.border_b_1())
                .border_color(th.divider)
                .bg(with_alpha(th.fg, 0.02))
                .child(card)
                .into_any_element()
        };
        let writing = || match slot.open {
            Some(open) => self.writing(open, at, th, lang),
            // It folds away with what it had.
            None => div().p(px(12.0)).child(self.text.render(&format!("review-left-{id}"), &slot.comment.text, 12.5)),
        };
        div()
            .relative()
            .w_full()
            // The code goes on underneath as something that can be selected.
            .block_mouse_except_scroll()
            .cursor(CursorStyle::Arrow)
            .font_family(th.fonts.ui)
            .child(Reveal::new(
                SharedString::from(box_key(id)),
                box_open,
                box_there.then(|| thread(writing())),
            ))
            .child(Reveal::new(
                SharedString::from(said_key(id)),
                said_open,
                said_there.then(|| thread(self.said(slot.comment, is_editable && is_said, at, th, lang))),
            ))
            .when(slot.open.is_some() && self.jump.is_none(), |d| {
                d.child(keep_in_view(scroll, self.look.clone(), false))
            })
            .into_any_element()
    }

    /// The lines of a comment that aren't among the changes, as they were.
    fn apart(&self, comment: &DraftComment, at: &At, th: KarasTheme, lang: Lang) -> Option<Div> {
        let (id, was) = (&comment.id, &comment.anchor.lines);
        let why = match at {
            At::Rows(_) => return None,
            At::Gone => note(outdated_note(lang), th),
            At::Beyond => {
                let text = tr(
                    lang,
                    "This code isn't among the changes shown here. The comment still fits it.",
                    "这段代码不在现在显示的改动里，评论仍然对得上。",
                );
                div().text_size(px(11.5)).line_height(px(16.0)).text_color(th.muted_fg).child(text)
            }
        };
        let was = div()
            .key(SharedString::from(format!("review-outdated-{id}")))
            .border_b_1()
            .border_color(th.divider)
            .child(div().px(px(12.0)).py(px(7.0)).child(why))
            .child(code_box(id, was, &comment.path, th));
        Some(div().child(was))
    }

    fn editor(&self, editor: Editor<'_>, th: KarasTheme, lang: Lang) -> Div {
        let Editor { field, input, written, height } = editor;
        let (write_id, preview_id, field_id, shown_id) = match field {
            Field::Comment => (
                "review-comment-write",
                "review-comment-preview",
                "review-comment-input",
                "review-comment-previewed",
            ),
            Field::Opinion => (
                "review-opinion-write",
                "review-opinion-preview",
                "review-opinion-input",
                "review-opinion-previewed",
            ),
        };
        let previews = self.previewed.contains(&field);
        let tab = |id: &'static str, label: &'static str, shows: bool| {
            let is_on = previews == shows;
            div()
                .key(id)
                .h(px(33.0))
                .px(px(13.0))
                .flex()
                .items_center()
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .border_x_1()
                .border_color(if is_on { th.border } else { gpui::transparent_black() })
                // The line below the tabs is open under the one that is shown.
                .when(is_on, |d| d.mb(px(-1.0)).bg(th.card).text_color(th.fg))
                .when(!is_on, |d| d.text_color(th.muted_fg).hover(move |s| s.text_color(th.fg)))
                .on_click(self.click(ReviewAct::Preview(field, shows)))
                .child(label)
        };
        let tabs = div()
            .w_full()
            .h(px(33.0))
            .flex()
            .bg(head_ground(th))
            .border_b_1()
            .border_color(th.border)
            .child(tab(write_id, tr(lang, "Write", "编写"), false).border_l_0())
            .child(tab(preview_id, tr(lang, "Preview", "预览"), true));
        let (input, focus) = input;
        let body = if previews {
            let empty = written.trim().is_empty();
            div()
                .track_focus(focus)
                .key(shown_id)
                .w_full()
                .min_h(px(height))
                .px(px(4.0))
                .py(px(4.0))
                .when(empty, |d| {
                    let nothing = tr(lang, "Nothing to preview", "没有可预览的内容");
                    d.text_size(px(12.5)).text_color(th.muted_fg).child(nothing)
                })
                .when(!empty, |d| d.child(self.text.render(shown_id, written, 12.5)))
        } else {
            let focus = focus.clone();
            div()
                .key(field_id)
                .w_full()
                .min_h(px(height))
                .px(px(9.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(with_alpha(th.primary, 0.6))
                .bg(with_alpha(th.fg, 0.02))
                .cursor(CursorStyle::IBeam)
                // Also below what is written.
                .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
                .child(input.clone())
        };
        div().w_full().flex().flex_col().child(tabs).child(div().p(px(8.0)).child(body))
    }

    /// Where a comment is written.
    fn writing(&self, open: &OpenComment, at: &At, th: KarasTheme, lang: Lang) -> Div {
        let foot = div().w_full().px(px(8.0)).pb(px(8.0)).flex().items_center().justify_end().gap(px(6.0));
        let foot = if self.asks_to_discard {
            let lost = tr(lang, "It isn't added yet", "还没有添加，要放弃吗？");
            foot.child(
                div().flex_1().min_w_0().truncate().text_size(px(11.5)).text_color(th.warning).child(lost),
            )
            .child(
                button("review-discard", tr(lang, "Discard", "放弃"), Weight::Danger, th)
                    .on_click(self.click(ReviewAct::Discard)),
            )
            .child(
                button("review-keep-writing", tr(lang, "Keep writing", "继续写"), Weight::Plain, th)
                    .on_click(self.click(ReviewAct::KeepWriting)),
            )
        } else {
            let add = match (open.is_new, self.draft.comments.is_empty()) {
                (false, _) => tr(lang, "Update comment", "更新评论"),
                (_, true) => tr(lang, "Start a review", "开始评审"),
                _ => tr(lang, "Add review comment", "添加评审评论"),
            };
            foot.child(
                button("review-cancel", tr(lang, "Cancel", "取消"), Weight::Plain, th)
                    .on_click(self.click(ReviewAct::Cancel)),
            )
            .child(
                button("review-add", main_label(add), Weight::Main, th)
                    .when(open.written.trim().is_empty(), |d| d.opacity(0.55))
                    .on_click(self.click(ReviewAct::Add)),
            )
        };
        let editor = Editor {
            field: Field::Comment,
            input: &self.comment_input,
            written: &open.written,
            height: 78.0,
        };
        div()
            .children(self.apart(&open.comment, at, th, lang))
            .children(lines_said(&open.comment.anchor.lines, lang).map(|lines| about_lines(lines, th)))
            .child(self.editor(editor, th, lang))
            .child(foot)
    }

    /// A comment that was added.
    fn said(&self, comment: &DraftComment, is_editable: bool, at: &At, th: KarasTheme, lang: Lang) -> Div {
        let id = &comment.id;
        let act = |name: &str, icon, label, act: ReviewAct| {
            let on = self.on.clone();
            icon_btn(format!("review-{name}-{id}"), icon, label, None, th, move || on(act.clone()))
        };
        let actions = is_editable.then(|| {
            div()
                .flex_shrink_0()
                .flex()
                .child(act("edit", "icons/pencil.svg", tr(lang, "Edit", "编辑"), ReviewAct::Edit(id.clone())))
                .child(act("delete", "icons/trash-2.svg", tr(lang, "Delete", "删除"), ReviewAct::Delete(id.clone())))
        });
        let head = div()
            .w_full()
            .h(px(36.0))
            .pl(px(12.0))
            .pr(px(6.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .child(portrait(th))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.fg)
                    .child(tr(lang, "You", "你")),
            )
            .when(comment.at > 0, |d| {
                d.child(div().min_w_0().truncate().text_size(px(11.5)).text_color(th.muted_fg).child(clock(comment.at)))
            })
            .child(tag(tr(lang, "Pending", "待提交"), th.warning))
            .when(*at == At::Gone, |d| d.child(tag(tr(lang, "Outdated", "已过时"), th.muted_fg)))
            .child(div().flex_1())
            .children(actions);
        let content = div()
            .key(SharedString::from(said_key(id)))
            .children(self.apart(comment, at, th, lang))
            .children(lines_said(&comment.anchor.lines, lang).map(|lines| about_lines(lines, th)))
            .child(head)
            .child(div().px(px(12.0)).pt(px(1.0)).pb(px(11.0)).child(self.text.render(
                &format!("review-text-{id}"),
                &comment.text,
                12.5,
            )));
        div().child(content)
    }

    /// What is over the changes: how far one is, those sent before, and what finishes the review.
    pub fn toolbar(&self, bar: Toolbar, th: KarasTheme, lang: Lang) -> Div {
        let Toolbar { scope, viewed, files, can_finish, is_narrow } = bar;
        let all = files > 0 && viewed == files;
        let progress = (files > 0).then(|| {
            let color = if all { th.success } else { th.muted_fg };
            let text = if is_narrow {
                format!("{viewed}/{files}")
            } else if lang == Lang::Zh {
                format!("已看过 {viewed}/{files}")
            } else {
                format!("{viewed}/{files} viewed")
            };
            div()
                .key("review-progress")
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .child(if all {
                    svg_icon("icons/check-circle.svg", 13.0, color).into_any_element()
                } else {
                    ring(viewed as f32 / files as f32, th).into_any_element()
                })
                .child(div().min_w_0().truncate().child(text))
        });
        let sent = self.history.len();
        let history = (sent > 0).then(|| {
            div()
                .key("review-history")
                .h(px(26.0))
                .px(px(7.0))
                .flex_shrink_0()
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .hover(move |s| s.bg(th.hover).text_color(th.fg))
                .active(|s| s.opacity(0.76))
                .tooltip(tooltip_view(tr(lang, "Reviews sent", "评审历史"), None, th))
                .on_click(self.click(ReviewAct::ShowHistory))
                .child(svg_icon("icons/history.svg", 13.0, th.muted_fg))
                .child(sent.to_string())
        });
        let count = self.draft.comments.len();
        let finish = can_finish.then(|| {
            let label = if self.is_sending {
                tr(lang, "Submitting…", "正在提交…")
            } else {
                tr(lang, "Finish review", "完成评审")
            };
            let is_open = matches!(self.finish, Some(Finish::Open));
            let (_, text) = green(th);
            let count = (count > 0).then(|| format!("({count})"));
            button("review-finish", label, Weight::Main, th)
                .when(self.is_sending, |d| d.opacity(0.6))
                .children(count)
                .child(svg_icon("icons/chevron-down.svg", 11.0, with_alpha(text, 0.85)))
                .on_click(self.click(ReviewAct::Finish(!is_open)))
        });
        let bar = div()
            .w_full()
            .h(px(42.0))
            .flex_shrink_0()
            .pl(px(if scope.is_some() { 5.0 } else { 12.0 }))
            .pr(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .children(scope)
            .children(progress)
            .children(history)
            .child(div().flex_1())
            .children(finish);
        // The form says it itself while it is open.
        let trouble = self.trouble.filter(|_| self.finish.is_none()).map(|why| {
            div().px(px(12.0)).pb(px(8.0)).child(div().key("review-trouble").child(note(why.to_string(), th)))
        });
        div()
            .w_full()
            .flex_shrink_0()
            .border_b_1()
            .border_color(th.divider)
            .child(bar)
            .children(trouble)
    }

    /// The form over the changes that sends the review.
    pub fn finish_form(&self, width: f32, th: KarasTheme, lang: Lang) -> Option<AnyElement> {
        let finish = self.finish?;
        let (draft, input, trouble, gone) = match finish {
            Finish::Open => (self.draft, &self.opinion_input, self.trouble, false),
            Finish::Leaving(ClosedForm { draft, opinion, trouble }) => {
                (draft, opinion, trouble.as_deref(), true)
            }
        };
        let title = tr(lang, "Finish your review", "完成评审");
        let close = self.on.clone();
        let head = div()
            .h(px(40.0))
            .pl(px(14.0))
            .pr(px(7.0))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(th.divider)
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.fg)
                    .child(title),
            )
            .child(icon_btn("review-finish-close", "icons/x.svg", tr(lang, "Close", "关闭"), None, th, move || {
                close(ReviewAct::Finish(false))
            }));
        let editor = Editor { field: Field::Opinion, input, written: &draft.opinion, height: 78.0 };
        let field = self.editor(editor, th, lang);
        let choices = Verdict::ALL.into_iter().map(|verdict| {
            let (id, label, about) = match verdict {
                Verdict::Comment => (
                    "review-verdict-comment",
                    tr(lang, "Comment", "仅评论"),
                    tr(lang, "Feedback without a decision", "只提意见，不下结论"),
                ),
                Verdict::Approve => (
                    "review-verdict-approve",
                    tr(lang, "Approve", "批准"),
                    tr(lang, "The changes are fine, the agent goes on", "改动没问题，让智能体继续"),
                ),
                Verdict::Changes => (
                    "review-verdict-changes",
                    tr(lang, "Request changes", "要求修改"),
                    tr(lang, "The agent deals with this before it goes on", "让智能体先处理这些意见，再继续"),
                ),
            };
            let is_on = draft.verdict == verdict;
            let circle = div()
                .mt(px(2.0))
                .size(px(14.0))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(if is_on { th.primary } else { with_alpha(th.muted_fg, 0.7) })
                .when(is_on, |d| d.border_4());
            div()
                .key(id)
                .w_full()
                .px(px(6.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .flex()
                .items_start()
                .gap(px(9.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(with_alpha(th.fg, 0.05)))
                .on_click(self.click(ReviewAct::Decide(verdict)))
                .child(circle)
                .child(
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(th.fg)
                                .child(label),
                        )
                        .child(div().mt(px(1.0)).text_size(px(11.5)).text_color(th.muted_fg).child(about)),
                )
        });
        let trouble = trouble.map(|why| {
            div().px(px(14.0)).pb(px(10.0)).child(div().key("review-trouble").child(note(why.to_string(), th)))
        });
        let submit = match self.is_sending {
            true => tr(lang, "Submitting…", "正在提交…"),
            false => tr(lang, "Submit review", "提交评审"),
        };
        let foot = div()
            .px(px(10.0))
            .py(px(9.0))
            .border_t_1()
            .border_color(th.divider)
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .key("review-count")
                    .flex_1()
                    .min_w_0()
                    .pl(px(4.0))
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(th.muted_fg)
                    .child(comment_count(draft.comments.len(), lang)),
            )
            .child(
                button("review-finish-cancel", tr(lang, "Cancel", "取消"), Weight::Plain, th)
                    .on_click(self.click(ReviewAct::Finish(false))),
            )
            .child(
                button("review-submit", main_label(submit), Weight::Main, th)
                    .when(self.is_sending, |d| d.opacity(0.6))
                    .on_click(self.click(ReviewAct::Submit)),
            );
        let card = div()
            .key("review-form")
            .w(px((width - 16.0).min(420.0)))
            .rounded(px(10.0))
            .border_1()
            .border_color(th.border)
            .bg(th.popover)
            .shadow_lg()
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(head)
            .child(field)
            .child(div().px(px(8.0)).pb(px(10.0)).flex().flex_col().gap(px(1.0)).children(choices))
            .children(trouble)
            .child(foot);
        let on = self.on.clone();
        let ground = div()
            .absolute()
            .inset_0()
            .pt(px(40.0))
            .pr(px(8.0))
            .flex()
            .items_start()
            .justify_end()
            // Down from a bit above its place, where the button is.
            .child(come_and_go("review-form-motion", gone, -6.0, div().child(card)));
        Some(if gone {
            ground.into_any_element()
        } else {
            // A click beside it closes it. The toolbar stays free, whose button does so too.
            let beside = div()
                .absolute()
                .top(px(43.0))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    on(ReviewAct::Finish(false));
                });
            div().absolute().inset_0().child(beside).child(ground).into_any_element()
        })
    }

    /// The page in place of the changes.
    pub fn page(&self, page: &ReviewPage, scroll: &ScrollHandle, th: KarasTheme, lang: Lang) -> AnyElement {
        let on = self.on.clone();
        let (key, title, content) = match page {
            ReviewPage::History => {
                let rows = self.history.iter().map(|sent| self.history_entry(sent, th, lang));
                let list = framed(th).children(rows);
                let title = tr(lang, "Reviews sent", "评审历史").to_string();
                ("review-history-page".to_string(), title, div().px(px(8.0)).child(list))
            }
            ReviewPage::Sent { sent, missing } => (
                format!("review-sent-{}", sent.review.id),
                match sent.at {
                    // Only the conversation knows of it.
                    0 => sent.review.summary(lang),
                    at => format!("{} · {}", clock(at), sent.review.summary(lang)),
                },
                self.sent(sent, *missing, th, lang),
            ),
        };
        let bar = div()
            .h(px(42.0))
            .px(px(8.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(icon_btn("review-back", "icons/chevron-left.svg", tr(lang, "Back", "返回"), None, th, move || {
                on(ReviewAct::Back)
            }))
            .child(
                div()
                    .key("review-page-title")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.fg)
                    .child(title),
            )
            .children(self.delete_button(page, th, lang));
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(selection_surface(Surface::Changes, scroll.clone(), || {}))
            .child(
                div()
                    .id(SharedString::from(format!("{key}-scroll")))
                    .track_scroll(scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(px(16.0))
                    .child(content),
            );
        let page = div().flex_1().min_h_0().w_full().flex().flex_col().child(bar).child(body);
        slide_page_entrance(SharedString::from(key), 1.0, page)
    }

    /// Forgets the review on this page, if it is among those kept.
    fn delete_button(&self, page: &ReviewPage, th: KarasTheme, lang: Lang) -> Option<AnyElement> {
        let ReviewPage::Sent { sent, .. } = page else { return None };
        let id = sent.review.id.clone();
        if !self.history.iter().any(|kept| kept.review.id == id) {
            return None;
        }
        if self.asks_to_delete {
            let again = tr(lang, "Click again to delete", "再点一次删除");
            let again = button("review-delete-sent", again, Weight::Danger, th);
            return Some(again.on_click(self.click(ReviewAct::DeleteSent(id))).into_any_element());
        }
        let on = self.on.clone();
        let label = tr(lang, "Delete this review", "删除这次评审");
        Some(icon_btn("review-delete-sent", "icons/trash-2.svg", label, None, th, move || {
            on(ReviewAct::DeleteSent(id.clone()))
        }))
    }

    fn history_entry(&self, sent: &SentReview, th: KarasTheme, lang: Lang) -> impl IntoElement {
        let review = &sent.review;
        let is_first = self.history.first().is_some_and(|first| first.review.id == review.id);
        let words = review.excerpt().split_whitespace().collect::<Vec<_>>().join(" ");
        let color = verdict_color(review.verdict, th);
        div()
            .key(SharedString::from(format!("review-entry-{}", review.id)))
            .w_full()
            .px(px(12.0))
            .py(px(9.0))
            .when(!is_first, |d| d.border_t_1().border_color(th.divider))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .active(|s| s.opacity(0.76))
            .on_click(self.click(ReviewAct::ShowSent(review.id.clone())))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(svg_icon(verdict_icon(review.verdict), 13.0, color))
                    .child(tag(review.verdict.label(lang), color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(th.muted_fg)
                            .child(format!("{} · {}", clock(sent.at), review.summary(lang))),
                    ),
            )
            .when(!words.is_empty(), |d| {
                d.child(div().truncate().text_size(px(12.5)).text_color(th.fg).child(words))
            })
    }

    fn sent(&self, sent: &SentReview, missing: Option<usize>, th: KarasTheme, lang: Lang) -> Div {
        let review = &sent.review;
        let missing = missing.and_then(|at| review.comments.get(at)).map(|comment| {
            let text = if lang == Lang::Zh {
                format!("{} 的这段代码已变，或不在当前改动里了。这里是提交时的样子。", comment.place())
            } else {
                format!(
                    "The code at {} has changed or is no longer part of the changes. This is how it was.",
                    comment.place()
                )
            };
            div().key("review-missing").child(note(text, th))
        });
        let color = verdict_color(review.verdict, th);
        let head = div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .text_size(px(12.5))
            .child(portrait(th))
            .child(div().text_color(th.fg).child(tr(lang, "You reviewed the changes", "你评审了改动")))
            .child(tag(review.verdict.label(lang), color));
        div()
            .w_full()
            .px(px(8.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(head)
            .children(missing)
            .children(whole(&format!("sent-{}", review.id), review, 12.5, |_| None, &self.text))
    }
}

impl<'a> Placed<'a> {
    /// The comments below the row `i`.
    pub fn below(&self, i: usize, p: &ReviewProps<'a>, scroll: &ScrollHandle, th: KarasTheme, lang: Lang) -> Vec<AnyElement> {
        let here = |at: &At| matches!(at, At::Rows(rows) if *rows.end() == i);
        let here = self.slots.iter().filter(|(_, at)| here(at));
        let goes_on = i + 1 < self.rows;
        here.map(|(slot, at)| p.slot(*slot, at, goes_on, scroll, self.is_editable, th, lang)).collect()
    }

    /// Those whose lines aren't among the rows.
    pub fn lost(&self, p: &ReviewProps<'a>, scroll: &ScrollHandle, th: KarasTheme, lang: Lang) -> Vec<AnyElement> {
        let lost = self.slots.iter().filter(|(_, at)| !matches!(at, At::Rows(_)));
        lost.map(|(slot, at)| p.slot(*slot, at, false, scroll, self.is_editable, th, lang)).collect()
    }

    /// The row `i` is what is being written about.
    pub fn is_written_about(&self, i: usize) -> bool {
        self.slots.iter().any(|(slot, at)| slot.open.is_some() && matches!(at, At::Rows(rows) if rows.contains(&i)))
    }

    /// The file of the first one, for comments without a change.
    pub fn files(&self) -> Vec<(&'a str, Placed<'a>)> {
        let mut files: Vec<(&'a str, Placed<'a>)> = Vec::new();
        for (slot, at) in &self.slots {
            let file = slot.comment.file.as_str();
            let entry = (*slot, at.clone());
            match files.iter_mut().find(|(name, _)| *name == file) {
                Some((_, placed)) => placed.slots.push(entry),
                None => files.push((file, Placed { slots: vec![entry], ..*self })),
            }
        }
        files
    }
}

impl Jump {
    /// Marks the row `i` for a moment, and scrolls to the first.
    pub fn mark(&self, i: usize, p: &ReviewProps<'_>, scroll: &ScrollHandle, th: KarasTheme) -> Option<AnyElement> {
        if !self.rows.contains(&i) {
            return None;
        }
        let light = div().absolute().inset_0().bg(with_alpha(th.primary, 0.28)).with_animation(
            SharedString::from(format!("review-jump-{}-{i}", self.seq)),
            Animation::new(Duration::from_millis(2200)),
            |el, t| el.opacity(((1.0 - t) * 2.0).min(1.0)),
        );
        let first = *self.rows.start() == i;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(light)
                .when(first, |d| d.child(keep_in_view(scroll, p.look.clone(), true)))
                .into_any_element(),
        )
    }
}

/// Stands for the user, who has no picture in Karas.
fn portrait(th: KarasTheme) -> Div {
    div()
        .size(px(20.0))
        .flex_shrink_0()
        .rounded_full()
        .bg(with_alpha(th.primary, 0.18))
        .flex()
        .items_center()
        .justify_center()
        .child(svg_icon("icons/user.svg", 12.0, th.primary))
}

/// Which lines a comment is about, over it.
fn about_lines(lines: String, th: KarasTheme) -> Div {
    div()
        .w_full()
        .px(px(12.0))
        .py(px(6.0))
        .border_b_1()
        .border_color(th.divider)
        .text_size(px(11.5))
        .text_color(th.muted_fg)
        .child(lines)
}

pub fn note(text: impl Into<SharedString>, th: KarasTheme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(5.0))
        .text_size(px(11.5))
        .line_height(px(16.0))
        .text_color(th.warning)
        .child(div().flex_shrink_0().pt(px(2.0)).child(svg_icon("icons/history.svg", 11.5, th.warning)))
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// All that a review says: the opinion on the whole, then each comment. `go` leads to the code of one.
fn whole(
    key: &str,
    review: &Review,
    font: f32,
    go: impl Fn(usize) -> Option<OnReviewClick>,
    text: &ReviewText,
) -> Vec<AnyElement> {
    let opinion = (!review.opinion.is_empty()).then(|| {
        let opinion = text.render(&format!("review-opinion-{key}"), &review.opinion, font);
        framed(text.theme).px(px(12.0)).py(px(10.0)).child(opinion).into_any_element()
    });
    let comments = review.comments.iter().enumerate();
    let comments = comments.map(|(i, c)| about(&format!("{key}-{i}"), c, font, go(i), text).into_any_element());
    opinion.into_iter().chain(comments).collect()
}

/// One comment of a review that was sent: where, the code, and what was said. `go` leads there.
fn about(key: &str, comment: &Comment, font: f32, go: Option<OnReviewClick>, text: &ReviewText) -> Div {
    let (th, lang) = (text.theme, text.lang);
    let head = div()
        .key(SharedString::from(format!("review-place-{key}")))
        .w_full()
        .h(px(30.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(7.0))
        .bg(head_ground(th))
        .border_b_1()
        .border_color(th.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(th.fonts.mono)
                .text_size(px(11.0))
                .child(comment.place()),
        )
        .when(comment.is_outdated, |d| d.child(tag(tr(lang, "Outdated", "已过时"), th.warning)));
    let head = match go {
        Some(go) => head
            .text_color(th.fg_secondary)
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.text_color(th.primary))
            .tooltip(tooltip_view(tr(lang, "Show in the changes", "在改动里查看"), None, th))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                go();
            }),
        None => head.text_color(th.fg_secondary),
    };
    framed(th)
        .child(head)
        .when(comment.is_outdated, |d| {
            let was = tr(lang, "The code had changed before this was sent", "提交时这段代码已经变了");
            d.child(div().px(px(12.0)).py(px(6.0)).child(note(was, th)))
        })
        .child(code_box(key, &comment.lines, Path::new(&comment.file), th))
        .child(
            div()
                .px(px(12.0))
                .py(px(10.0))
                .border_t_1()
                .border_color(th.border)
                .child(text.render(&format!("review-words-{key}"), &comment.text, font)),
        )
}

type OnReviewClick = Box<dyn Fn() + 'static>;

/// A review in the conversation: a line that unfolds what was said.
pub struct ReviewCard<'a> {
    /// Its id names the card: that of the message is another once the session has it, and may be
    /// that of a message in another session.
    pub review: &'a Arc<Review>,
    /// The size of what is said in the conversation.
    pub font: f32,
    /// What the search found something in is marked and open.
    pub found: Option<Hsla>,
    pub open_state: &'a OpenState,
    pub text: ReviewText,
    pub on_set_open: Arc<dyn Fn(String, bool) + 'static>,
    pub on: OnReview,
    /// What shows below it under the mouse.
    pub actions: Option<AnyElement>,
}

/// The group that `ReviewCard::actions` show with.
pub fn card_group(review: &Review) -> SharedString {
    SharedString::from(format!("review-grp-{}", review.id))
}

impl ReviewCard<'_> {
    pub fn render(self) -> AnyElement {
        let (th, lang, review) = (self.text.theme, self.text.lang, self.review);
        let font = (self.font - 1.0).max(10.0);
        let key = format!("review-{}", review.id);
        let (open, there) = resolve_open(self.open_state, &key, self.found.is_some());
        let (on_set_open, toggled) = (self.on_set_open, key.clone());
        let color = verdict_color(review.verdict, th);
        let line = div()
            .key(SharedString::from(format!("review-card-{}", review.id)))
            .max_w_full()
            .min_w_0()
            .h(px(28.0))
            .px(px(8.0))
            .rounded(px(7.0))
            .when_some(self.found, |d, found| d.bg(found))
            .flex()
            .items_center()
            .gap(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .text_size(px(font))
            .text_color(th.muted_fg)
            .on_click(move |_, _, _| on_set_open(toggled.clone(), !open))
            .child(svg_icon(verdict_icon(review.verdict), 13.0, color))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(th.fg)
                    .child(tr(lang, "You reviewed the changes", "你评审了改动")),
            )
            .child(tag(review.verdict.label(lang), color))
            .when(!review.comments.is_empty(), |d| {
                d.child(div().flex_shrink_0().child(comment_count(review.comments.len(), lang)))
            })
            .child(rotating_chevron(
                SharedString::from(format!("review-chev-{}", review.id)),
                open,
                10.5,
                th.muted_fg,
            ));
        let details = there.then(|| {
            let go = |i: usize| -> Option<OnReviewClick> {
                let (on, review) = (self.on.clone(), review.clone());
                Some(Box::new(move || on(ReviewAct::GoTo(review.clone(), i))))
            };
            let details = div()
                .key(SharedString::from(format!("review-details-{}", review.id)))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(whole(&review.id, review, font, go, &self.text));
            div().pt(px(6.0)).child(details).into_any_element()
        });
        div()
            .w_full()
            .min_w_0()
            .group(card_group(review))
            .flex()
            .justify_end()
            .child(
                div()
                    .relative()
                    .w_full()
                    .max_w(px(600.0))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().w_full().flex().justify_end().child(line))
                    .child(Reveal::new(SharedString::from(format!("{key}-body")), open, details))
                    .children(self.actions),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_shows_at_once_and_gets_its_colours_later() {
        let text = "export const a: string = 'b'".to_string();
        let line = |n| Line { kind: LineKind::Added, number: Some(n), text: text.clone() };
        let lines: Vec<Line> = (1..=200).map(line).collect();
        let code = code_of("long", &lines, Path::new("a.ts"), true);
        assert!(code.coloured.get().is_none(), "the frame waited for it");
        assert_eq!(code.plain.len(), 200);
        let start = Instant::now();
        while code.coloured.get().is_none() {
            assert!(start.elapsed() < Duration::from_secs(60), "it never got its colours");
            std::thread::sleep(Duration::from_millis(5));
        }
        let again = code_of("long", &lines, Path::new("a.ts"), true);
        assert!(again.coloured.get().is_some_and(|rows| rows.iter().all(|row| !row.marks.is_empty())));
    }
}
