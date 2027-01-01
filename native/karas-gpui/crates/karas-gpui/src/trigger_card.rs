//! What a trigger sent, as a card: which one it was, what the bot is to do, and what came.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, FontWeight, HighlightStyle, Hsla, SharedString, StyledText, div, prelude::*, px,
    relative,
};
use karas_core::i18n::{Lang, tr};
use karas_core::triggers::Event;

use crate::chat_selection::{SelectableText, selectable_message, selectable_plain_text};
use crate::chat_view::{OpenState, resolve_open};
use crate::components::svg_icon;
use crate::mark::Key;
use crate::motion::Reveal;
use crate::theme::{KarasTheme, with_alpha};

/// How many lines of what came are shown until all is asked for.
const LINES: usize = 6;
const LINE: f32 = 1.65;
const PAD: f32 = 12.0;
const ICON: f32 = 28.0;
const GAP: f32 = 10.0;

pub struct TriggerCard<'a> {
    pub id: &'a str,
    pub event: &'a Event,
    /// When it came, in words.
    pub came: Option<String>,
    /// How large an answer is written.
    pub size: f32,
    /// Its ground if it has what is searched for.
    pub found: Option<Hsla>,
    /// That is in what came, which may be hidden.
    pub is_found_inside: bool,
    pub open_state: &'a OpenState,
    pub on_set_open: Arc<dyn Fn(String, bool)>,
    pub actions: AnyElement,
    pub th: KarasTheme,
    pub lang: Lang,
}

/// What its actions show up with.
pub fn trigger_group(id: &str) -> SharedString {
    format!("trigger-grp-{id}").into()
}

impl TriggerCard<'_> {
    pub fn render(self) -> AnyElement {
        let Self { id, event, size, th, lang, .. } = self;
        let key = |part: &str| SharedString::from(format!("trigger-{part}-{id}"));
        let icon = div()
            .size(px(ICON))
            .flex_shrink_0()
            .rounded(px(8.0))
            .bg(with_alpha(th.primary, 0.16))
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon("icons/zap.svg", 15.0, th.primary));
        let kind = tr(lang, "Trigger", "触发器");
        let meta = self.came.map_or_else(|| kind.to_string(), |came| format!("{kind} · {came}"));
        let who = div()
            .flex_1()
            .min_w_0()
            .line_height(relative(1.35))
            .child(
                div()
                    .key(key("name"))
                    .truncate()
                    .text_size(px(size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(event.trigger.clone()),
            )
            .child(div().truncate().text_size(px(size - 2.5)).text_color(th.muted_fg).child(meta));
        let head = div()
            .pl(px(PAD))
            .pr(px(PAD))
            .py(px(11.0))
            .flex()
            .items_center()
            .gap(px(GAP))
            .child(icon)
            .child(who)
            // There is only something to copy if something came.
            .when(!event.text.is_empty(), |d| d.child(self.actions));
        let prompt = (!event.prompt.is_empty()).then(|| {
            div()
                .key(key("prompt"))
                // Where the name begins.
                .pl(px(PAD + ICON + GAP))
                .pr(px(PAD))
                .pb(px(PAD))
                .text_size(px(size))
                .line_height(relative(1.6))
                .child(selectable_plain_text(key("prompt-text"), event.prompt.clone(), th))
        });
        let well = (!event.text.is_empty()).then(|| {
            let well = div()
                .key(key("well"))
                .mx(px(PAD))
                .mb(px(PAD))
                .px(px(PAD))
                .py(px(10.0))
                .rounded(px(8.0))
                // Deeper than the card in every theme.
                .bg(with_alpha(th.sidebar_bg, if th.dark { 0.8 } else { 0.9 }));
            well.child(what_came(id, event, size - 1.5, self.is_found_inside, self.open_state, self.on_set_open, th, lang))
        });
        div()
            .key(key("card"))
            .group(trigger_group(id))
            .w_full()
            .min_w_0()
            .rounded(px(12.0))
            .border_1()
            .border_color(with_alpha(th.fg, 0.11))
            .bg(self.found.unwrap_or(with_alpha(th.card, 0.55)))
            .text_color(th.fg)
            .flex()
            .flex_col()
            .child(head)
            .children(prompt)
            .children(well)
            .into_any_element()
    }
}

/// It is shown as it came: someone else wrote it, so no Markdown is read, and no picture or link.
#[allow(clippy::too_many_arguments)]
fn what_came(
    id: &str,
    event: &Event,
    size: f32,
    is_found: bool,
    open_state: &OpenState,
    on_set_open: Arc<dyn Fn(String, bool)>,
    th: KarasTheme,
    lang: Lang,
) -> Reveal {
    let text = SharedString::from(event.text.clone());
    let first = text.len() - text.trim_start().len();
    let first = first + text[first..].find('\n').unwrap_or(text.len() - first);
    let strong = HighlightStyle {
        color: Some(th.fg),
        // The font that comes with Karas has nothing between regular and bold.
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let styled = StyledText::new(text.clone()).with_highlights([(0..first, strong)]);
    let words = div()
        .font_family(th.fonts.mono)
        .text_size(px(size))
        .line_height(px(size * LINE))
        .text_color(th.fg_secondary)
        .child(SelectableText::new(format!("trigger-text-{id}"), text.clone(), styled, th));

    let key = format!("trigger-{id}");
    let open = resolve_open(open_state, &key, false).0 || is_found;
    let label = match (open, text.lines().count()) {
        (true, _) => tr(lang, "Show less", "收起").to_string(),
        // A few long ones take up many.
        (false, ..=LINES) => tr(lang, "Show all", "显示全部").to_string(),
        (false, lines) => match lang {
            Lang::En => format!("Show all {lines} lines"),
            Lang::Zh => format!("显示全部 {lines} 行"),
        },
    };
    let button = div()
        .key(SharedString::from(format!("trigger-more-{id}")))
        .pt(px(6.0))
        .text_size(px(size - 0.5))
        .line_height(px(size + 3.5))
        .text_color(th.primary)
        .cursor(CursorStyle::PointingHand)
        .hover(|s| s.opacity(0.8))
        .on_click({
            let key = key.clone();
            move |_, _, _| on_set_open(key.clone(), !open)
        })
        .child(label);
    // What is searched for stays in sight.
    let more = div().flex().when(!is_found, |d| d.child(button));

    let line = size * LINE;
    let room = line * LINES as f32;
    let exact = Rc::new(Cell::new(None));
    let measured = exact.clone();
    let words = selectable_message(text, room, line, move |height| measured.set(Some(height)), words.into_any_element());
    Reveal::new(SharedString::from(key), open, Some(words)).peek(room, exact, more.into_any_element())
}
