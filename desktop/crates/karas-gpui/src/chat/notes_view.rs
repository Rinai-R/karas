//! Notes on pictures outside of the viewer: with the message that is being written, and in the
//! conversation once they were sent.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyElement, App, CursorStyle, Div, FontWeight, Hsla, ImageSource, ObjectFit, Pixels, Point,
    SharedString, Stateful, Window, canvas, div, img, prelude::*, px, relative,
};
use karas_core::review::review_drafts::{Base, NotedPicture, PassageNote, count_marks};
use karas_core::review::{Change, Picture, Quoted, Review, count_changes, count_notes};
use karas_core::system::i18n::{Lang, tr};

use crate::chat::open_state::{OpenState, resolve_open};
use crate::chat::steps::ask_in_view;
use crate::content::chat_selection::selectable_plain_text;
use crate::content::image_cache::{Thumb, load_any_image_ref, thumb};
use crate::content::rich_media::LightboxItem;
use crate::inspector::review_view::card_group;
use crate::picture::notes::{self, Mark, PICKED, Shape};
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::note_field::disc;
use crate::ui::theme::{KarasTheme, with_alpha};

pub enum NotesAct {
    /// Goes on with one of the pictures.
    Open(usize),
    /// With where the mouse was then.
    Remove(Point<Pixels>),
    Undo,
    /// The mouse came onto the line that says they were removed, or onto its button to undo that,
    /// or left it.
    Hover { on: RemovedPart, is_over: bool, at: Point<Pixels> },
    /// Takes that line away.
    Forget,
    /// Changes the notes that were first sent with the review with this id.
    Change(String),
    /// Something with a note on a reply, by its id.
    Passage(PassageAct),
}

pub enum PassageAct {
    Edit(String),
    Remove(String),
    /// Shows what it is on.
    Show(String),
    /// Shows what the `at`th note of a review that was sent is on.
    GoTo { review: String, at: usize },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RemovedPart {
    Line,
    Undo,
}

pub type OnNotes = Arc<dyn Fn(NotesAct) + 'static>;

/// How high the copies are that are drawn from, sharp as large as a card shows them.
const CARD: f32 = 280.0;
const ROW: f32 = 36.0;
/// A picture this much wider than high has its notes below it.
const WIDE: f32 = 2.2;
const BESIDE: f32 = 264.0;
/// More notes than these on a picture are folded.
const SHOWN: usize = 4;

fn composer_row(th: KarasTheme) -> gpui::Div {
    div()
        .mt(px(10.0))
        .px(px(10.0))
        .rounded(px(10.0))
        .bg(with_alpha(th.fg, 0.045))
        .flex()
        .items_center()
        .gap(px(14.0))
}

fn close_button(id: &'static str, tip: &'static str, th: KarasTheme) -> Stateful<gpui::Div> {
    div()
        .key(id)
        .size(px(22.0))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .tooltip(tooltip_view(tip, None, th))
        .child(svg_icon("icons/x.svg", 12.0, th.muted_fg))
}

/// Says that the notes were removed from the composer, and gives them back.
pub fn removed_notes(count: usize, th: KarasTheme, lang: Lang, on: OnNotes) -> AnyElement {
    let label = match (count, lang) {
        (0, Lang::Zh) => "没有修改批注".to_string(),
        (0, Lang::En) => "The notes stay as they were".to_string(),
        (count, Lang::Zh) => format!("已移除 {count} 条批注"),
        (1, Lang::En) => "1 note removed".to_string(),
        (count, Lang::En) => format!("{count} notes removed"),
    };
    let forgets = on.clone();
    let hover = |part| {
        let on = on.clone();
        move |is_over: &bool, window: &mut Window, _: &mut App| {
            on(NotesAct::Hover { on: part, is_over: *is_over, at: window.mouse_position() });
        }
    };
    let (over_line, over_undo) = (hover(RemovedPart::Line), hover(RemovedPart::Undo));
    let undo = div()
        .key("composer-notes-undo")
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(th.hover))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.fg)
        .on_hover(over_undo)
        .on_click(move |_, _, _| on(NotesAct::Undo))
        .child(tr(lang, "Undo", "撤销"));
    let close = close_button("composer-notes-forget", tr(lang, "Close", "关闭"), th)
        // It is where they were removed, and a double click there isn't meant for it.
        .on_click(move |click, _, _| if click.click_count() < 2 { forgets(NotesAct::Forget) });
    composer_row(th)
        .key("composer-notes-removed")
        .py(px(5.0))
        .text_size(px(12.0))
        .text_color(th.muted_fg)
        .on_hover(over_line)
        .child(div().flex_1().child(label))
        .child(div().flex().items_center().gap(px(2.0)).child(undo).child(close))
        .into_any_element()
}

/// The notes that go with what is in the composer. `passages` are those on replies, by their numbers.
pub fn composer_notes(
    notes: &[NotedPicture],
    follows: Option<&Base>,
    passages: &[(usize, PassageNote)],
    th: KarasTheme,
    lang: Lang,
    on: OnNotes,
) -> Option<AnyElement> {
    if notes.is_empty() && passages.is_empty() {
        return None;
    }
    let numbers = passages.iter().map(|(number, note)| {
        let (on, id) = (on.clone(), note.id.clone());
        let says: String = note.text.split_whitespace().collect::<Vec<_>>().join(" ");
        div()
            .key(SharedString::from(format!("composer-note-{number}")))
            .p(px(2.0))
            .rounded_full()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .tooltip(tooltip_view(says, None, th))
            .on_click(move |_, _, _| on(NotesAct::Passage(PassageAct::Show(id.clone()))))
            .child(disc(*number, PICKED, 18.0))
    });
    let numbers = (!passages.is_empty()).then(|| {
        div().min_w_0().max_w(px(240.0)).flex().flex_wrap().gap(px(2.0)).children(numbers)
    });
    let pictures = notes.iter().enumerate().map(|(at, picture)| {
        let on = on.clone();
        let copy = copy_of(picture);
        let shown = match thumb(&copy, "", ROW) {
            Some(Thumb::Ready(small)) => img(ImageSource::Render(small.render))
                .size_full()
                .rounded(px(5.0))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Some(Thumb::Missing) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon("icons/image.svg", 13.0, th.muted_fg))
                .into_any_element(),
            _ => ask_in_view(copy, String::new(), ROW),
        };
        let count = div()
            .absolute()
            .right(px(-5.0))
            .top(px(-5.0))
            .h(px(16.0))
            .min_w(px(16.0))
            .px(px(4.0))
            .rounded_full()
            .bg(th.primary)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.0))
            .font_weight(FontWeight::BOLD)
            .text_color(th.primary_fg)
            .child(picture.marks.len().to_string());
        let count = (!picture.marks.is_empty()).then_some(count);
        let frame = div()
            .size_full()
            .rounded(px(6.0))
            .overflow_hidden()
            .border_1()
            .border_color(th.border)
            .bg(th.code_bg)
            .child(shown);
        div()
            .key(SharedString::from(format!("composer-notes-{at}")))
            .relative()
            .flex_shrink_0()
            .w(px(ROW * 1.5))
            .h(px(ROW))
            .cursor(CursorStyle::PointingHand)
            .tooltip(tooltip_view(tr(lang, "Go on with these notes", "继续修改这些批注"), None, th))
            .on_click(move |_, _, _| on(NotesAct::Open(at)))
            .child(frame)
            .children(count)
    });
    let changed = follows.map(|base| {
        let changed = base.changed(notes);
        match count_changes(changed.iter().flat_map(|(_, changes)| changes), lang) {
            none if none.is_empty() => tr(lang, "Click a picture to change its notes", "点图片修改批注").to_string(),
            all => format!("{all}{}", tr(lang, ". Only that is sent.", "，只发这些。")),
        }
    });
    let (head, more) = match changed {
        Some(changed) => (tr(lang, "Changing your notes", "正在修改批注").to_string(), changed),
        None => (
            count_notes(count_marks(notes) + passages.len(), notes.len(), lang),
            tr(lang, "Sent with this message", "随这条消息一起发送").to_string(),
        ),
    };
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(
            div()
                .truncate()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if follows.is_some() { th.primary } else { th.fg })
                .child(head),
        )
        .child(
            div()
                .truncate()
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .child(more),
        );
    let pictures = div().min_w_0().flex().flex_wrap().gap(px(12.0)).children(pictures);
    let pictures = (!notes.is_empty()).then_some(pictures);
    let remove = match follows {
        Some(_) => div()
            .key("composer-notes-remove")
            .flex_shrink_0()
            .rounded(px(6.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .px(px(8.0))
            .py(px(4.0))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(th.muted_fg)
            .child(tr(lang, "Cancel", "取消")),
        None => close_button("composer-notes-remove", tr(lang, "Remove the notes", "移除批注"), th),
    };
    let remove = remove.on_click(move |click, _, _| on(NotesAct::Remove(click.position())));
    let row = composer_row(th).when(follows.is_some(), |d| d.bg(with_alpha(th.primary, 0.10)));
    let row = row.key("composer-notes").py(px(8.0)).children(pictures).children(numbers).child(words).child(remove);
    Some(row.into_any_element())
}

fn copy_of(picture: &NotedPicture) -> Arc<str> {
    picture.copy().to_string_lossy().into()
}

/// What later messages changed, by the review the notes were first sent with and their numbers.
pub type Changed = HashMap<String, BTreeMap<usize, Change>>;

/// Notes in the conversation.
pub struct NotesCard<'a> {
    pub review: &'a Arc<Review>,
    /// Its pictures as they were, if this Karas sent it.
    pub noted: Option<&'a [NotedPicture]>,
    /// Those of the notes that it changes, as these were first sent.
    pub first: Option<&'a [NotedPicture]>,
    pub changed: Option<&'a BTreeMap<usize, Change>>,
    /// Those of the message, in which its own come last.
    pub images: &'a [String],
    /// What else came with it: other pictures and files.
    pub others: Vec<AnyElement>,
    pub cwd: &'a str,
    pub font: f32,
    pub found: Option<Hsla>,
    pub open_state: &'a OpenState,
    pub on_set_open: Arc<dyn Fn(String, bool) + 'static>,
    pub on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
    pub on_notes: OnNotes,
    pub actions: Option<AnyElement>,
    pub th: KarasTheme,
    pub lang: Lang,
}

/// How many images of a message are the pictures of its notes. An agent that has them as files has
/// none.
pub fn own_images(review: &Review, images: &[String]) -> usize {
    let own = review.sent_pictures();
    if images.len() >= own { own } else { 0 }
}

/// A line of what is said about a picture.
struct Said {
    number: usize,
    colour: u32,
    words: Option<String>,
    was: Option<String>,
    moved: bool,
    /// What became of it later.
    state: Option<&'static str>,
}

impl NotesCard<'_> {
    pub fn render(mut self) -> AnyElement {
        let (th, review) = (self.th, self.review);
        let mut own = self.images[self.images.len() - own_images(review, self.images)..].iter();
        let mut first = 0;
        let mut pictures = Vec::new();
        for (at, picture) in review.pictures.iter().enumerate() {
            let noted = self.noted.and_then(|noted| noted.get(at));
            let image = if picture.sent.is_empty() { None } else { own.next() };
            pictures.push(self.picture(at, picture, noted, image, first));
            first += picture.notes.len();
        }
        let passages = review.passages.iter().enumerate().map(|(at, note)| self.passage(at, note, first + 1 + at));
        let passages: Vec<_> = passages.collect();
        let others = std::mem::take(&mut self.others);
        let card = div()
            .key(SharedString::from(format!("notes-card-{}", review.id)))
            .relative()
            .w(px(580.0))
            .max_w_full()
            .min_w_0()
            .p(px(12.0))
            .rounded(px(14.0))
            .bg(self.found.unwrap_or(th.user_bubble_bg))
            .border_1()
            // Stands out on a frosted ground too.
            .border_color(with_alpha(th.fg, 0.13))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .when(!others.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(8.0)).children(others)))
            .when(review.follows.is_some(), |d| {
                let head = div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .text_size(px((self.font - 1.0).max(10.0)))
                    .text_color(th.muted_fg)
                    .child(svg_icon("icons/pencil.svg", 12.0, th.muted_fg))
                    .child(
                        div()
                            .text_color(th.fg)
                            .font_weight(FontWeight::MEDIUM)
                            .child(tr(self.lang, "Changed notes", "修改了批注")),
                    )
                    .child(review.summary(self.lang));
                d.child(head)
            })
            .when(!review.opinion.is_empty(), |d| {
                let words = SharedString::from(format!("notes-said-{}", review.id));
                d.child(
                    div()
                        .px(px(2.0))
                        .text_size(px(self.font))
                        .line_height(px(self.font * 1.52))
                        .text_color(th.fg)
                        .child(selectable_plain_text(words, review.opinion.clone(), th)),
                )
            })
            .children(pictures)
            .when(!passages.is_empty(), |d| {
                d.child(div().w_full().flex().flex_col().gap(px(11.0)).children(passages))
            })
            .children(self.actions.take());
        div()
            .w_full()
            .min_w_0()
            .group(card_group(review))
            .flex()
            .justify_end()
            .child(card)
            .into_any_element()
    }

    /// What the agent had said, and below it what the user says about that.
    fn passage(&self, at: usize, note: &Quoted, number: usize) -> Div {
        let (th, small) = (self.th, (self.font - 1.0).max(10.0));
        let (on, review) = (self.on_notes.clone(), self.review.id.clone());
        let said = div()
            .key(SharedString::from(format!("notes-passage-said-{}-{at}", self.review.id)))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.text_color(th.fg).border_color(th.primary))
            .tooltip(tooltip_view(tr(self.lang, "Show it in the reply", "在回复里查看"), None, th))
            .on_click(move |_, _, _| on(NotesAct::Passage(PassageAct::GoTo { review: review.clone(), at })))
            .pl(px(8.0))
            .border_l_2()
            .border_color(with_alpha(th.muted_fg, 0.35))
            .text_size(px(small - 0.5))
            .line_height(px(small * 1.45))
            .text_color(th.muted_fg)
            .line_clamp(3)
            .child(note.words().split_whitespace().collect::<Vec<_>>().join(" "));
        let id = SharedString::from(format!("notes-passage-{}-{number}", self.review.id));
        let words = div()
            .text_size(px(small))
            .line_height(px(small * 1.45))
            .text_color(th.fg)
            .child(selectable_plain_text(id, note.text.clone(), th));
        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(8.0))
            .child(div().pt(px((small * 1.45 - 16.0) / 2.0)).child(disc(number, PICKED, 16.0)))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.0)).child(said).child(words))
    }

    fn picture(
        &self,
        at: usize,
        picture: &Picture,
        noted: Option<&NotedPicture>,
        image: Option<&String>,
        first: usize,
    ) -> Div {
        let (th, small) = (self.th, (self.font - 1.0).max(10.0));
        // Of a change only what is new about it.
        let only = noted.filter(|_| !picture.changes.is_empty()).map(|noted| {
            let is_told = |number| picture.changes.iter().any(|change| Some(change.number) == number);
            let marks = noted.marks.iter().filter(|mark| is_told(mark.number)).cloned().collect();
            NotedPicture { marks, ..noted.clone() }
        });
        let noted = only.as_ref().or(noted);
        let key = format!("{}-{at}", self.review.id);
        let open_key = format!("notes-more-{key}");
        let (is_open, _) = resolve_open(self.open_state, &open_key, self.found.is_some());
        let all = self.lines(picture, noted, first);
        // One more line would take as much room as saying so.
        let shown = if is_open || all.len() <= SHOWN + 1 { all.len() } else { SHOWN };
        let rest = all.len() - shown;
        let lines = all.into_iter().take(shown).map(|Said { number, colour, words, was, moved, state }| {
            let line = small * 1.45;
            let text = |words: String, part: &str| {
                if words.is_empty() {
                    return tr(self.lang, "See the picture", "见图中标记").into_any_element();
                }
                let id = SharedString::from(format!("notes-line-{key}-{number}{part}"));
                selectable_plain_text(id, words, th).into_any_element()
            };
            let words = words.map(|words| {
                let colour = if words.is_empty() { th.muted_fg } else { th.fg };
                div().text_color(colour).child(text(words, ""))
            });
            let was = was.map(|was| {
                let was = div().text_color(th.muted_fg).line_through().child(text(was, "-was"));
                was.text_size(px(small - 0.5))
            });
            let words = div().children(words).children(was);
            let is_past = state.is_some();
            let moved = moved.then(|| tr(self.lang, "Moved", "已移动"));
            let tag = state.or(moved).map(|label| {
                div()
                    .flex_shrink_0()
                    .px(px(6.0))
                    .rounded(px(5.0))
                    .bg(with_alpha(th.muted_fg, 0.14))
                    .text_size(px(10.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.muted_fg)
                    .child(label)
            });
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(px(8.0))
                .when(is_past, |d| d.opacity(0.62))
                .child(div().pt(px((line - 16.0) / 2.0)).child(disc(number, colour, 16.0)))
                .child(words.flex_1().min_w_0().text_size(px(small)).line_height(px(line)))
                .children(tag)
        });
        let lines: Vec<_> = lines.collect();
        let rest = (rest > 0).then(|| {
            let (on, more) = (self.on_set_open.clone(), open_key.clone());
            div()
                .key(SharedString::from(open_key))
                .pl(px(24.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .cursor(CursorStyle::PointingHand)
                .text_size(px(small - 0.5))
                .text_color(th.muted_fg)
                .hover(move |s| s.text_color(th.fg))
                .on_click(move |_, _, _| on(more.clone(), true))
                .child(match self.lang {
                    Lang::Zh => format!("还有 {rest} 条"),
                    Lang::En => format!("{rest} more"),
                })
                .child(svg_icon("icons/chevron-down.svg", 10.5, th.muted_fg))
        });
        let has_places = !picture.places.is_empty() || picture.drawn_from.is_some();
        let places = has_places.then(|| self.places(&key, picture, first, small));
        let name = Path::new(&picture.name).file_name().unwrap_or_default().to_string_lossy();
        let name = if picture.name.starts_with('/') { name.into_owned() } else { picture.name.clone() };
        let list = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().truncate().text_size(px(11.0)).text_color(th.muted_fg).child(name.clone()))
            .children(lines)
            .children(rest)
            .children(places);
        let marked: Vec<String> = image.into_iter().chain([&picture.sent]).cloned().collect();
        let Some((aspect, shown)) = self.shown(&key, name, noted, marked, first) else {
            return div().w_full().child(list);
        };
        let mut shown = shown;
        shown.style().aspect_ratio = Some(aspect);
        match aspect > WIDE {
            true => div().w_full().flex().flex_col().gap(px(9.0)).child(shown.w_full()).child(list),
            false => {
                let wide = BESIDE.min(CARD * 1.3 * aspect);
                let shown = shown.w(relative(0.47)).max_w(px(wide));
                div().w_full().flex().items_start().gap(px(14.0)).child(shown).child(list)
            }
        }
    }

    /// Where the notes are on their page, or what the diagram is drawn from, which is for the agent
    /// and folded.
    fn places(&self, key: &str, picture: &Picture, first: usize, small: f32) -> Div {
        let th = self.th;
        let open_key = format!("notes-places-{key}");
        let (is_open, _) = resolve_open(self.open_state, &open_key, self.found.is_some());
        let (on, turned) = (self.on_set_open.clone(), open_key.clone());
        let head = div()
            .key(SharedString::from(open_key))
            .flex()
            .items_center()
            .gap(px(4.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(small - 0.5))
            .text_color(th.muted_fg)
            .hover(move |s| s.text_color(th.fg))
            .on_click(move |_, _, _| on(turned.clone(), !is_open))
            .child(match picture.drawn_from {
                Some(_) => tr(self.lang, "The diagram's source, for the agent", "图的源码（给智能体）"),
                None => tr(self.lang, "Details for the agent", "给智能体的定位信息"),
            })
            .child(svg_icon(if is_open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, 10.5, th.muted_fg));
        let line = |part: String, text: String| {
            div()
                .text_size(px((small - 1.0).max(10.0)))
                .line_height(px(small * 1.4))
                .text_color(th.muted_fg)
                .child(selectable_plain_text(SharedString::from(format!("notes-place-{key}-{part}")), text, th))
        };
        let places = (first + 1..).zip(&picture.places).filter(|_| is_open);
        let lines = places.map(|(number, place)| line(number.to_string(), format!("{number}. {place}")));
        let source = picture.drawn_from.as_ref().filter(|_| is_open);
        let source = source.map(|from| line("source".into(), from.source().to_string()).font_family(th.fonts.mono));
        div().w_full().min_w_0().flex().flex_col().gap(px(5.0)).child(head).children(lines).children(source)
    }

    /// What is said about a picture.
    fn lines(&self, picture: &Picture, noted: Option<&NotedPicture>, first: usize) -> Vec<Said> {
        let mark = |number: usize| {
            let marks = noted.map_or(&[][..], |noted| &noted.marks);
            match picture.changes.is_empty() {
                true => marks.get(number - first - 1),
                // One that was taken back is only known from the start.
                false => marks.iter().find(|mark| mark.number == Some(number)).or_else(|| {
                    self.first?.iter().flat_map(|picture| &picture.marks).nth(number - 1)
                }),
            }
        };
        let colour = |number: usize| match mark(number) {
            Some(mark) if mark.line.len() > 1 && !mark.is_box => notes::DRAWN,
            None if number > first && picture.is_drawn(number - first - 1) => notes::DRAWN,
            _ => PICKED,
        };
        let notes = (first + 1..).zip(&picture.notes).map(|(number, words)| {
            let state = self.changed.and_then(|changed| changed.get(&number)).map(|change| match &change.now {
                Some(now) if now == words => tr(self.lang, "Moved", "已移动"),
                Some(_) => tr(self.lang, "Changed", "已修改"),
                None => tr(self.lang, "Taken back", "已撤回"),
            });
            Said { number, colour: colour(number), words: Some(words.clone()), was: None, moved: false, state }
        });
        let changes = picture.changes.iter().map(|change| {
            let Change { number, was, now, moved } = change;
            // A later message may have changed it once more.
            let later = self.changed.and_then(|changed| changed.get(number)).filter(|last| *last != change);
            let state = match now {
                Some(_) => later.map(|last| match last.now == *now {
                    true => tr(self.lang, "Moved", "已移动"),
                    false => tr(self.lang, "Changed", "已修改"),
                }),
                None => Some(tr(self.lang, "Taken back", "已撤回")),
            };
            let was = was.clone().filter(|_| !change.is_only_moved());
            Said { number: *number, colour: colour(*number), words: now.clone(), was, moved: *moved, state }
        });
        notes.chain(changes).collect()
    }

    /// The picture with its numbers, and how wide it is for its height. `None` if there is none.
    fn shown(
        &self,
        key: &str,
        title: String,
        noted: Option<&NotedPicture>,
        marked: Vec<String>,
        first: usize,
    ) -> Option<(f32, gpui::Stateful<Div>)> {
        let th = self.th;
        let cwd = self.cwd.to_string();
        // Its numbers are drawn here, as those on the picture that was sent get too small. That one
        // is all there is of what another Karas sent.
        let copy = noted.map(|noted| (copy_of(noted), Some(noted)));
        let sent = marked.iter().map(|image| (image.as_str().into(), None));
        let mut sources = copy.into_iter().chain(sent);
        let (image, numbers, state) = sources.find_map(|(image, noted): (Arc<str>, _)| {
            let state = thumb(&image, &cwd, CARD);
            (!matches!(state, Some(Thumb::Missing))).then_some((image, noted, state))
        })?;
        let known = noted.map(|noted| noted.size[0] as f32 / noted.size[1].max(1) as f32);
        let (aspect, picture) = match state {
            Some(Thumb::Ready(small)) => {
                let aspect = small.width as f32 / small.height.max(1) as f32;
                let picture = img(ImageSource::Render(small.render)).size_full().rounded(px(7.0));
                (aspect, picture.object_fit(ObjectFit::Fill).into_any_element())
            }
            _ => (known.unwrap_or(1.6), ask_in_view(image, cwd.clone(), CARD)),
        };
        let numbers = numbers.cloned().map(|noted| {
            let paint = canvas(
                |_, _, _| {},
                move |bounds, (), window, cx| {
                    let whole = bounds.map(f32::from);
                    let marks = Mark::all_of(&noted, [whole.size.width, whole.size.height]);
                    let numbers = Mark::numbers(&marks, first);
                    for (shape, number) in Shape::small(&marks, whole).iter().zip(numbers) {
                        shape.paint(number, false, window, cx);
                    }
                },
            );
            paint.absolute().inset_0()
        });
        let (open, original) = (self.on_open_lightbox.clone(), noted.cloned());
        let shown = div()
            .key(SharedString::from(format!("notes-picture-{key}")))
            .relative()
            .flex_shrink_0()
            .rounded(px(8.0))
            .overflow_hidden()
            .border_1()
            .border_color(with_alpha(th.border, 0.9))
            .bg(th.code_bg)
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.border_color(th.primary))
            .on_click(move |_, _, _| {
                let whole = marked.iter().find_map(|image| load_any_image_ref(image, &cwd));
                let item = whole.map(|whole| LightboxItem {
                    title: title.clone(),
                    render: whole.render,
                    width: whole.width,
                    height: whole.height,
                    source_path: None,
                    drawing: None,
                });
                if let Some(item) = item.or_else(|| notes::item_of(original.as_ref()?)) {
                    open(item);
                }
            })
            .child(picture)
            .children(numbers);
        Some((aspect.clamp(0.4, 8.0), shown))
    }
}

/// A file that went with a message.
pub fn file_chip(path: &str, th: KarasTheme) -> AnyElement {
    let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
    div()
        .key(SharedString::from(format!("msg-file-{name}")))
        .max_w_full()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(7.0))
        .bg(th.muted)
        .border_1()
        .border_color(with_alpha(th.border, 0.7))
        .flex()
        .items_center()
        .gap(px(5.0))
        .child(svg_icon("icons/paperclip.svg", 11.5, th.muted_fg))
        .child(div().truncate().text_size(px(11.0)).text_color(th.muted_fg).child(name))
        .into_any_element()
}
