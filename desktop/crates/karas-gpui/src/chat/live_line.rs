//! The last line of the feed: what the agent is at, and for how long.

use chrono::{DateTime, Utc};
use gpui::{AnyElement, SharedString, div, prelude::*, px};
use karas_core::system::i18n::{Lang, tr};
use karas_core::transcript::{ChatItem, ChatItemKind};
use crate::ui::mark::Key;
use crate::ui::motion::rise_in;
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::KarasTheme;

fn format_elapsed_mmss(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

/// What the agent is at, where no step says so itself. `turn_secs` is for how long it has worked.
pub(super) fn live_status(items: &[ChatItem], turn_secs: u64) -> Status {
    let said = |it: &&ChatItem| {
        matches!(it.kind, ChatItemKind::Assistant { .. } | ChatItemKind::User { .. })
    };
    let mut since = items.iter().rev().take_while(|it| !said(it));
    if since.any(|it| matches!(it.kind, ChatItemKind::Thinking { .. })) {
        return Status::Think;
    }
    // What was said before this turn isn't what it writes now.
    let writes = items.last().is_some_and(|it| {
        matches!(it.kind, ChatItemKind::Assistant { .. })
            && DateTime::parse_from_rfc3339(&it.time)
                .is_ok_and(|at| (Utc::now() - at.to_utc()).num_seconds() <= turn_secs as i64)
    });
    if writes { Status::Write } else { Status::Work }
}

pub(super) fn live_label(status: Status, lang: Lang) -> &'static str {
    match status {
        Status::Think => tr(lang, "Thinking…", "思考中…"),
        Status::Write => tr(lang, "Writing…", "正在写…"),
        Status::Ask => tr(lang, "Waiting for your answer", "等你回答"),
        _ => tr(lang, "Working…", "执行中…"),
    }
}

/// Where a message is that the status of its session doesn't show yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Sending,
    Arrived,
    Stopping,
}

impl Way {
    pub(super) fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Sending => tr(lang, "Sending…", "正在发送…"),
            Self::Arrived => live_label(Status::Work, lang),
            Self::Stopping => tr(lang, "Stopping…", "正在停止…"),
        }
    }
}

pub(super) fn waiting_label(background: usize, lang: Lang) -> SharedString {
    match (background, lang) {
        (n, Lang::Zh) => format!("等待 {n} 个后台任务").into(),
        (1, _) => "Waiting for a background task".into(),
        (n, _) => format!("Waiting for {n} background tasks").into(),
    }
}

/// The last line of the feed, in the style of a step. Without a `label` the step above says what
/// goes on, and only the time of the whole turn is left to tell.
pub(super) fn render_live_line(
    id: SharedString,
    status: Status,
    label: Option<SharedString>,
    elapsed_secs: Option<u64>,
    size: f32,
    th: KarasTheme,
    lang: Lang,
) -> AnyElement {
    let clock = elapsed_secs.map(format_elapsed_mmss).map(|clock| match label {
        Some(_) => clock,
        None => format!("{} {clock}", tr(lang, "Total", "共")),
    });
    let mark = label.is_some().then(|| status_mark("chat-live", status, 14.0, th));
    let line = div()
        .key("chat-working-line")
        .h(px(size + 12.0))
        .max_w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_color(th.muted_fg)
        .child(div().size(px(14.0)).flex_shrink_0().children(mark))
        .when_some(label, |d, label| {
            d.child(
                div()
                    .key("chat-working-label")
                    .min_w_0()
                    .truncate()
                    .text_size(px(size + 0.5))
                    .child(label),
            )
        })
        .when_some(clock, |d, clock| {
            d.child(
                div()
                    .key("chat-working-clock")
                    .flex_shrink_0()
                    .text_size(px(size - 1.0))
                    .font_family(th.fonts.mono)
                    .child(clock),
            )
        });
    // Its end belongs to the actions of a message of the user's above.
    rise_in(id, 0.0, 180, div().w_full().pr(px(96.0)).flex().child(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_agent_is_at_is_told_by_what_it_did_since_it_last_spoke() {
        let time = (Utc::now() - chrono::Duration::seconds(30)).to_rfc3339();
        let item = |kind| ChatItem { id: String::new(), time: time.clone(), kind };
        let said = || item(ChatItemKind::Assistant { text: "So.".into() });
        let thought = || item(ChatItemKind::Thinking { text: "Hm.".into() });
        assert_eq!(live_status(&[], 60), Status::Work);
        assert_eq!(live_status(&[said(), thought()], 60), Status::Think);
        assert_eq!(live_status(&[thought(), said()], 60), Status::Write);
        // It said that before it was asked again.
        assert_eq!(live_status(&[thought(), said()], 5), Status::Work);
        assert_eq!(waiting_label(1, Lang::En), "Waiting for a background task");
        assert_eq!(waiting_label(2, Lang::En), "Waiting for 2 background tasks");
        assert_eq!(waiting_label(2, Lang::Zh), "等待 2 个后台任务");
    }
}
