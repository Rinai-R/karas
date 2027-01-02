//! The list of tasks of an agent.

use gpui::{CursorStyle, SharedString, div, prelude::*, px};
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::{Lang, tr};
use crate::chat::chat_view::ChatBodyProps;
use crate::chat::open_state::resolve_open;
use crate::ui::components::{status_dot, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{Reveal, rotating_chevron, tooltip_view};
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::with_alpha;

/// The key of a session's list of tasks among what is folded or unfolded.
pub(crate) fn todos_key(pane_id: &str) -> String {
    format!("todos-{pane_id}")
}

fn is_todo_done(status: &str) -> bool {
    matches!(status, "completed" | "done")
}

/// The line above the composer, the list it unfolds, and the mark below the composer.
pub(super) fn render_todos(
    p: &ChatBodyProps<'_>,
    pane: &HerdrPane,
    is_working: bool,
) -> (Option<impl IntoElement>, Reveal, Option<impl IntoElement>) {
    let (th, lang) = (p.theme, p.lang);
    // The agent's tasks: a line while there are some to do, and a mark below the composer once
    // they are done. Either unfolds the list.
    let todos = &p.transcript.todos;
    let next_todo = todos
        .iter()
        .find(|t| t.status == "in_progress")
        .or_else(|| todos.iter().find(|t| t.status == "pending"));
    let todos_done = todos.iter().filter(|t| is_todo_done(&t.status)).count();
    let todos_open = resolve_open(p.open_state, &todos_key(&pane.id), false).0;
    let todo_count = format!("{todos_done}/{}", todos.len());
    let todo_line = next_todo.map(|next| {
        let label = if next.active_form.is_empty() { &next.content } else { &next.active_form };
        let on_toggle = p.cb.on_toggle_todos.clone();
        div()
            .key("todo-line")
            .w_full()
            .h(px(26.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.0))
            .text_color(with_alpha(th.fg, 0.75))
            .hover(move |s| s.text_color(th.fg))
            .on_click(move |_, _, _| on_toggle())
            .child(rotating_chevron("todo-line-chev", todos_open, 12.0, th.muted_fg))
            .child(div().min_w_0().truncate().child(label.clone()))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .font_family(th.fonts.mono)
                    .text_color(with_alpha(th.muted_fg, 0.8))
                    .child(todo_count.clone()),
            )
    });
    let todo_list = (!todos.is_empty()).then(|| {
        let rows = todos.iter().map(|todo| {
            let current = todo.status == "in_progress";
            let mark = if is_todo_done(&todo.status) {
                svg_icon("icons/check.svg", 12.0, th.success).into_any_element()
            } else if current && is_working {
                status_mark("todo-current", Status::Work, 12.0, th).into_any_element()
            } else {
                let dot = if current { th.primary } else { with_alpha(th.muted_fg, 0.45) };
                status_dot(dot, 6.0).into_any_element()
            };
            div()
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(12.0))
                        .h(px(18.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mark),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(if current { th.fg } else { th.muted_fg })
                        .child(todo.content.clone()),
                )
        });
        div()
            .key("todo-list")
            .w_full()
            .pb(px(8.0))
            .child(
                // Not `key`: it scrolls and has padding.
                div()
                    .id("todo-list-scroll")
                    .w_full()
                    .max_h(px(220.0))
                    .overflow_y_scroll()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(10.0))
                    .bg(th.card)
                    .border_1()
                    .border_color(th.divider)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows),
            )
            .into_any_element()
    });
    let todo_list =
        Reveal::new(SharedString::from(format!("todo-list-{}", pane.id)), todos_open, todo_list);
    let todo_mark = (!todos.is_empty() && next_todo.is_none()).then(|| {
        let on_toggle = p.cb.on_toggle_todos.clone();
        div()
            .key("todo-mark")
            .flex()
            .items_center()
            .gap(px(4.5))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.text_color(th.fg))
            .on_click(move |_, _, _| on_toggle())
            .tooltip(tooltip_view(tr(lang, "All tasks done", "任务已全部完成"), None, th))
            .child(svg_icon("icons/check.svg", 11.0, th.success))
            .child(match lang {
                Lang::Zh => format!("{todo_count} 个任务"),
                Lang::En => format!("{todo_count} tasks"),
            })
            .child(rotating_chevron("todo-mark-chev", todos_open, 10.0, with_alpha(th.muted_fg, 0.68)))
    });
    (todo_line, todo_list, todo_mark)
}
