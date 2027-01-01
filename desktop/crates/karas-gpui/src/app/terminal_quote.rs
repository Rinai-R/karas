//! What is selected in the terminal, on its way to the composer or a side chat.

use std::sync::Arc;

use gpui::{AnyWindowHandle, Context, Div, Window, div, prelude::*};
use karas_core::system::i18n::tr;

use super::{KarasApp, defer_win};
use crate::chat::chat_view::ActiveSurface;
use crate::chat::side_chat::quote_block;
use crate::content::chat_selection::selected_text;
use crate::content::selection_bar::{SelectionAction, selection_bar};
use crate::terminal::excerpt::excerpt;

impl KarasApp {
    /// The terminal, with the bar for what is selected in it.
    pub(super) fn view_terminal(&self, window: AnyWindowHandle, cx: &Context<Self>) -> Div {
        let (lang, place) = (self.lang, self.terminal_view.read(cx).bar_place());
        let act = |run: fn(&mut Self, &mut Window, &mut Context<Self>)| -> Arc<dyn Fn()> {
            let (app, acx) = (cx.entity(), cx.to_async());
            Arc::new(move || defer_win(&acx, window, &app, run))
        };
        let bar = self.exits.here.terminal_selection.shown().map(|((), gone)| {
            let quote = self.can_quote_terminal().then(|| SelectionAction {
                id: "term-sel-quote",
                icon: "icons/quote.svg",
                label: tr(lang, "Quote", "引用"),
                run: act(Self::quote_terminal),
            });
            let side_chat = SelectionAction {
                id: "term-sel-side-chat",
                icon: "icons/columns-2.svg",
                label: tr(lang, "Side Chat", "侧聊"),
                run: act(Self::ask_about_terminal),
            };
            let place = move |width| place.borrow().as_ref()?.of_bar(width);
            selection_bar(gone, place, quote.into_iter().chain([side_chat]).collect(), self.theme)
        });
        div().relative().child(self.terminal_view.clone()).children(bar)
    }

    pub(super) fn has_picked_in_terminal(&self, cx: &Context<Self>) -> bool {
        self.terminal_view.read(cx).has_picked()
    }

    /// A plain shell has no conversation to quote into, only a side chat.
    pub(super) fn can_quote_terminal(&self) -> bool {
        self.active_pane().is_some_and(|pane| pane.has_agent())
    }

    /// What is selected in the terminal on screen, or else all that it shows.
    fn terminal_excerpt(&self, cx: &Context<Self>) -> Option<String> {
        if self.shown_surface() == ActiveSurface::Chat {
            return None;
        }
        let (pane, terminal) = (self.active_pane()?, self.terminal_view.read(cx));
        let text = terminal.selected_text().or_else(|| terminal.screen_text())?;
        excerpt(&text, &pane.conversation_title(), &pane.address, self.lang)
    }

    /// Puts it into the composer. That opens beside a terminal that is alone on screen, so that what
    /// it is about stays in sight.
    pub(super) fn quote_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let excerpt = self.terminal_excerpt(cx).filter(|_| self.can_quote_terminal());
        let Some(excerpt) = excerpt else { return self.say_nothing_to_quote(cx) };
        self.terminal_view.update(cx, |terminal, _| terminal.clear_selection());
        if self.shown_surface() == ActiveSurface::Terminal {
            self.switch_surface(ActiveSurface::Split, window, cx);
        }
        self.quote_into_composer(&quote_block(&excerpt), window, cx);
    }

    pub(super) fn ask_about_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(excerpt) = self.terminal_excerpt(cx) else { return self.say_nothing_to_quote(cx) };
        self.terminal_view.update(cx, |terminal, _| terminal.clear_selection());
        self.open_side_chat(Some(excerpt), window, cx);
    }

    /// For the keyboard. Selecting in the terminal ends a selection in the conversation, so one
    /// there is the newer.
    pub(super) fn quote_what_is_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.topics.is_shown() && selected_text().is_some() {
            self.quote_selection(window, cx);
        } else {
            self.quote_terminal(window, cx);
        }
    }

    fn say_nothing_to_quote(&mut self, cx: &mut Context<Self>) {
        let nothing = tr(self.lang, "Nothing is selected to quote", "没有选中可以引用的文字");
        self.flash_banner(nothing.to_string(), cx);
    }
}
