//! A message from another session: a line among the steps, which unfolds.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, CursorStyle, Div, ElementId, FontWeight, SharedString, Window, canvas, div,
    prelude::*, px, relative,
};
use karas_core::sessions::sender::Sender;
use karas_core::system::i18n::tr;
use karas_core::transcript::ChatItem;
use crate::chat::blocks::{FindMatchState, found_frame};
use crate::chat::chat_view::{ChatBodyProps, markdown_ctx};
use crate::chat::message::{
    clean_image_placeholder_lines, full_msg_time, render_message_images, render_msg_actions,
};
use crate::chat::open_state::resolve_open;
use crate::content::chat_selection::{selectable_cover, selectable_message, selectable_plain_text};
use crate::content::markdown::{
    LETTER_LINE, MarkdownRenderCtx, letter_start, render_markdown_message,
};
use crate::ui::avatar::{render_agent_mark, render_bot_avatar};
use crate::ui::components::svg_icon;
use crate::ui::mark::Key;
use crate::ui::motion::{HoverFade, Reveal, rotating_chevron, tooltip_view};
use crate::ui::theme::with_alpha;

/// How many lines there is room for in what another session sent once it is unfolded, until all is
/// asked for. That is three with gaps between them, or a title and a line.
const LETTER_LINES: f32 = 3.5;

/// How wide the icon of a step is, and how far the words are from it.
const STEP_ICON: f32 = 14.0;
const STEP_GAP: f32 = 8.0;

/// What a bot or another session sent with `hc send`. The user didn't write it, so it is no bubble,
/// but a line among the steps, which unfolds below.
pub(super) struct SessionMessage<'a> {
    pub(super) item: &'a ChatItem,
    pub(super) text: &'a str,
    pub(super) images: &'a [String],
    pub(super) sender: &'a Sender<'a>,
    pub(super) is_task: bool,
}

impl SessionMessage<'_> {
    pub(super) fn render(self, p: &ChatBodyProps<'_>, cwd: &str, font: f32, found: FindMatchState) -> AnyElement {
        let id = &self.item.id;
        let (th, size) = (p.theme, font);
        let text = clean_image_placeholder_lines(self.text, !self.images.is_empty());
        let start = letter_start(&text, cwd, th);
        let is_found = found != FindMatchState::None;
        let (open, mounted) = resolve_open(p.open_state, &letter_key(id), false);
        // What the search found may be further down.
        let was_found = !open && p.exits.here.found.contains_key(id);
        let (open, mounted) = (open || is_found, mounted || is_found || was_found);

        let line = SharedString::from(start.line);
        let pictures = self.images.len() + start.pictures;
        let room = || div().flex_1().min_w_0().relative().overflow_hidden();
        let fits = !start.more && self.images.is_empty();
        let whole = fits.then(|| {
            let words = selectable_plain_text(format!("hc-line-{id}"), line.clone(), th);
            let words = selectable_message(self.text.to_string(), size, size, |_| {}, words);
            (self.row(p, size, pictures, None), room().whitespace_nowrap().child(words))
        });
        // Unfolded, it would only be there twice.
        let begin = room().when(!open, |d| {
            let cover = selectable_cover(format!("hc-line-{id}"), self.text.to_string(), th);
            d.child(cut_line(line.clone(), size)).child(cover)
        });
        let letter = LetterRow {
            id: id.clone().into(),
            whole,
            cut: (self.row(p, size, pictures, Some((open, is_found))), begin),
            line,
            size,
            open,
            actions: render_msg_actions(
                id,
                // Unfolded, it is told there.
                if open { "" } else { &self.item.time },
                self.text,
                self.group(),
                p.copied(id),
                p.theme,
                p.lang,
                p.cb.on_quote_message.clone(),
                None,
                None,
                false,
            ),
            copied: p.copied(id).is_some(),
            chevron: rotating_chevron(
                SharedString::from(format!("hc-chev-{id}")),
                open,
                CHEVRON,
                p.theme.muted_fg,
            ),
        };
        let body = mounted.then(|| self.body(p, cwd, size, is_found || was_found));
        let card = div()
            .key(SharedString::from(format!("hc-card-{id}")))
            .group(self.group())
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(letter)
            .child(Reveal::new(SharedString::from(format!("hc-body-{id}")), open, body));
        found_frame(div().w_full(), found, p.theme).child(card).into_any_element()
    }

    fn group(&self) -> SharedString {
        SharedString::from(format!("hc-grp-{}", self.item.id))
    }

    /// Who it is from. `opens` tells whether the rest is unfolded, if there is any, and whether that
    /// is for a search, which then keeps it so.
    fn row(
        &self,
        p: &ChatBodyProps<'_>,
        size: f32,
        pictures: usize,
        opens: Option<(bool, bool)>,
    ) -> gpui::Stateful<Div> {
        let (th, id) = (p.theme, &self.item.id);
        let pictures = (pictures > 0).then(|| {
            div()
                .key(SharedString::from(format!("hc-pictures-{id}")))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(svg_icon("icons/image.svg", 12.0, th.muted_fg))
                .when(pictures > 1, |d| d.child(pictures.to_string()))
        });
        div()
            .key(SharedString::from(format!("hc-row-{id}")))
            .relative()
            .w_full()
            .min_w_0()
            .min_h(px(size + 15.0))
            .flex()
            .items_center()
            .gap(px(STEP_GAP))
            .text_size(px(size))
            .line_height(relative(1.45))
            .text_color(th.muted_fg)
            .when_some(opens.filter(|(_, is_found)| !is_found), |d, (open, _)| {
                let (key, on_set_open) = (letter_key(id), p.cb.on_set_open.clone());
                let ground = HoverFade::new(
                    SharedString::from(format!("hc-hover-{id}")),
                    with_alpha(th.fg, 0.04),
                    8.0,
                );
                d.cursor(CursorStyle::PointingHand)
                    .on_click(move |_, _, _| {
                        if !open {
                            // It starts out short again.
                            on_set_open(format!("{key}:all"), false);
                        }
                        on_set_open(key.clone(), !open);
                    })
                    .child(div().absolute().inset_0().left(px(-6.0)).right(px(-6.0)).child(ground))
            })
            .child(self.from(p))
            .children(pictures)
    }

    /// Who it is from. A click goes there.
    fn from(&self, p: &ChatBodyProps<'_>) -> impl IntoElement {
        let (th, lang) = (p.theme, p.lang);
        let face = match (self.sender.bot, self.sender.pane) {
            (Some(bot), _) => render_bot_avatar(bot, STEP_ICON, th),
            (None, Some(pane)) => render_agent_mark(pane.display_agent(), true, STEP_ICON, th),
            // On a ground of its own, or it would look like a command that was run.
            (None, None) => div()
                .size_full()
                .rounded(px(4.0))
                .bg(with_alpha(th.fg, 0.1))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon("icons/terminal.svg", 10.0, th.muted_fg))
                .into_any_element(),
        };
        let name = div()
            .key(SharedString::from(format!("hc-name-{}", self.sender.name)))
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .child(self.sender.name.clone());
        let task = self.is_task.then(|| {
            let task = div().flex_shrink_0().text_color(th.muted_fg);
            task.child(tr(lang, "Task", "任务"))
        });
        div()
            .key(SharedString::from(format!("hc-from-{}", self.item.id)))
            .flex_shrink_0()
            .max_w(relative(0.4))
            .flex()
            .items_center()
            .gap(px(STEP_GAP))
            // A step under what the agent says.
            .text_color(with_alpha(th.fg, 0.82))
            .child(div().size(px(STEP_ICON)).flex_shrink_0().child(face))
            .child(div().min_w_0().flex().items_center().gap(px(6.0)).children(task).child(name))
            .when_some(self.sender.pane, |d, pane| {
                let (id, on_open) = (pane.id.clone(), p.cb.on_open_session.clone());
                d.cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.text_color(th.primary))
                    .tooltip(tooltip_view(tr(lang, "Open its session", "打开它的会话"), None, th))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        on_open(id.clone());
                    })
            })
    }

    /// All of it, on a quiet ground below its line.
    fn body(
        &self,
        p: &ChatBodyProps<'_>,
        cwd: &str,
        size: f32,
        is_found: bool,
    ) -> AnyElement {
        let (th, id) = (p.theme, &self.item.id);
        let (thumbs, decoded_any) =
            render_message_images(id, self.images, cwd, th, p.lang, &p.cb.on_open_lightbox);
        let text = clean_image_placeholder_lines(self.text, decoded_any);
        let time = full_msg_time(&self.item.time, "%H:%M", p.lang).map(|time| {
            div()
                .text_size(px(size - 1.0))
                .line_height(px(size + 3.0))
                .text_color(th.muted_fg)
                .child(time)
        });
        let ground = div()
            .key(SharedString::from(format!("hc-ground-{id}")))
            // Its edge and its text are as far to the left and right of where the name begins.
            .ml(px(STEP_ICON + STEP_GAP - 4.0))
            .px(px(8.0))
            .pt(px(6.0))
            .pb(px(8.0))
            .rounded(px(10.0))
            .bg(with_alpha(th.fg, if th.dark { 0.045 } else { 0.035 }))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(time)
            .when(!thumbs.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap(px(8.0)).children(thumbs))
            })
            .when(!text.is_empty(), |d| d.child(self.words(text, p, cwd, size, is_found)));
        div().pt(px(2.0)).pb(px(4.0)).child(ground).into_any_element()
    }

    fn words(
        &self,
        text: String,
        p: &ChatBodyProps<'_>,
        cwd: &str,
        size: f32,
        is_found: bool,
    ) -> Reveal {
        let th = p.theme;
        let line = size * LETTER_LINE;
        let key = format!("{}:all", letter_key(&self.item.id));
        let open = resolve_open(p.open_state, &key, false).0 || is_found;
        let label = match open {
            true => tr(p.lang, "Show less", "收起"),
            false => tr(p.lang, "Show more", "展开"),
        };
        let on_set_open = p.cb.on_set_open.clone();
        let button = div()
            .key(SharedString::from(format!("more-hc-{}", self.item.id)))
            .pt(px(6.0))
            .text_size(px(size - 1.0))
            .line_height(px(size + 3.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(with_alpha(th.fg, 0.88))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.text_color(th.primary))
            .on_click({
                let key = key.clone();
                move |_, _, _| on_set_open(key.clone(), !open)
            })
            .child(label);
        let more = div().flex().when(!is_found, |d| d.child(button));
        let ctx = MarkdownRenderCtx { letter: true, ..markdown_ctx(p, cwd, &self.item.id, th, size) };
        let words = render_markdown_message(&text, &ctx);
        let exact = Rc::new(Cell::new(None));
        let measured = exact.clone();
        let words = selectable_message(
            self.text.to_string(),
            line * LETTER_LINES,
            line,
            move |height| measured.set(Some(height)),
            words,
        );
        Reveal::new(SharedString::from(key), open, Some(words))
            .peek(line * LETTER_LINES, exact, more.into_any_element())
    }
}

/// What tells whether a message from another session is unfolded.
fn letter_key(id: &str) -> String {
    format!("hc-{id}")
}

/// A line that ends in an ellipsis where the room does. GPUI's own is cut off after Chinese
/// punctuation, which it takes for narrower than it is within a line.
fn cut_line(line: SharedString, size: f32) -> impl IntoElement {
    let height = px(size * 1.45);
    canvas(
        move |room, window, _| {
            let width = room.size.width;
            let run = window.text_style().to_run(0);
            let shape = |text: SharedString| {
                let runs = [gpui::TextRun { len: text.len(), ..run.clone() }];
                window.text_system().shape_line(text, px(size), &runs, None)
            };
            let whole = shape(line.clone());
            if whole.width <= width {
                return whole;
            }
            let mut end = whole.closest_index_for_x(width);
            loop {
                let cut = shape(format!("{}…", line[..end].trim_end()).into());
                let Some(last) = line[..end].chars().next_back().filter(|_| cut.width > width) else {
                    return cut;
                };
                end -= last.len_utf8();
            }
        },
        move |room, line, window, cx| {
            // What can't be drawn has been logged where it was shaped.
            let _ = line.paint(room.origin, height, gpui::TextAlign::Left, None, window, cx);
        },
    )
    .w_full()
    .h(height)
}

const CHEVRON: f32 = 14.0;

/// It stands in the middle of this much room at the end of the line.
const CHEVRON_ROOM: f32 = 20.0;

/// What the actions of a message in one line take: its time and two buttons.
const ACTIONS: f32 = 92.0;

/// The line of a message from another session. Its actions only take room while the pointer is over
/// it, and it only unfolds if it doesn't fit beside them.
#[derive(IntoElement)]
struct LetterRow {
    id: ElementId,
    /// Who it is from and what it says, if this line is all there is.
    whole: Option<(gpui::Stateful<Div>, Div)>,
    cut: (gpui::Stateful<Div>, Div),
    line: SharedString,
    size: f32,
    open: bool,
    actions: gpui::Stateful<Div>,
    copied: bool,
    chevron: AnyElement,
}

impl RenderOnce for LetterRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| (false, false));
        let (is_over, is_cut) = *state.read(cx);
        let acts = is_over || self.copied;
        let end = div().size(px(CHEVRON_ROOM)).flex_shrink_0().flex().items_center().justify_center();
        let ((row, words), end) = match self.whole {
            Some(whole) if !is_cut && !self.open => (whole, end),
            _ => {
                let shown = if is_over || self.open { 0.75 } else { 0.0 };
                (self.cut, end.child(div().opacity(shown).child(self.chevron)))
            }
        };
        let measured = state.clone();
        let measure = canvas(
            move |room, window, cx| {
                let size = px(self.size);
                let run = window.text_style().to_run(self.line.len());
                let width = window.text_system().shape_line(self.line, size, &[run], None).width;
                let room = room.size.width - px(if acts { 0.0 } else { ACTIONS + STEP_GAP });
                measured.update(cx, |state, cx| {
                    if state.1 != (width > room) {
                        state.1 = width > room;
                        cx.notify();
                    }
                });
            },
            |_, (), _, _| {},
        );
        row.on_hover(move |over, _, cx| {
            state.update(cx, |state, cx| {
                state.0 = *over;
                cx.notify();
            })
        })
        .child(words.child(measure.absolute().inset_0()))
        .when(acts, |d| d.child(self.actions.min_w(px(ACTIONS)).justify_end()))
        .child(end)
    }
}
