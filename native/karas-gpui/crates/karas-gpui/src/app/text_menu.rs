//! The menu a right click opens on text: what is selected, a text field, or the terminal.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, DispatchPhase, Pixels, Point, ScrollEvent, Window, anchored, canvas,
    div, prelude::*, px,
};
use karas_core::i18n::tr;

use super::{ActiveModal, KarasApp};
use crate::chat_view::ActiveSurface;
use crate::components::{context_menu, floating, popover_menu_row, svg_icon};
use crate::copy_button::Copied;
use crate::macos_chrome::is_toolbar_copy;
use crate::mark::Key;
use crate::motion::{Inert, come_and_go};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
    SelectAll,
}

type Run = Box<dyn Fn(Edit, &mut Window, &mut App) -> Option<Copied>>;

pub struct TextMenu {
    at: Point<Pixels>,
    /// From the top, and whether each can be chosen.
    edits: Vec<(Edit, bool)>,
    run: Run,
}

impl TextMenu {
    /// Opens it where the mouse is. `run` does what was chosen, and if that is to copy something
    /// tells whether it worked.
    pub fn open(
        at: Point<Pixels>,
        edits: Vec<(Edit, bool)>,
        run: impl Fn(Edit, &mut Window, &mut App) -> Option<Copied> + 'static,
        window: &Window,
        cx: &mut App,
    ) {
        let menu = Rc::new(Self { at, edits, run: Box::new(run) });
        window.defer(cx, move |window, cx| {
            let Some(app) = window.root::<KarasApp>().flatten() else { return };
            app.update(cx, |app, cx| {
                app.sidebar_context_menu = None;
                app.text_menu = Some(menu);
                cx.notify();
            });
        });
    }
}

impl KarasApp {
    /// Any key closes the menu, before a text field or the terminal gets it. Escape does nothing else.
    pub(super) fn close_text_menu_on_keys(cx: &mut Context<Self>) {
        let app = cx.weak_entity();
        cx.intercept_keystrokes(move |event, _, cx| {
            let key = &event.keystroke;
            if key.key == "c" && key.modifiers.platform && is_toolbar_copy() {
                return;
            }
            let closed = app.update(cx, |app, cx| app.close_text_menu(cx)).unwrap_or(false);
            if closed && key.key == "escape" {
                cx.stop_propagation();
            }
        })
        .detach();
    }

    fn close_text_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = self.text_menu.take().is_some();
        if was_open {
            cx.notify();
        }
        was_open
    }

    /// Goes past what keeps selection toolbars from copying: this was chosen by the user.
    fn choose_edit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.text_menu.take() else { return };
        cx.notify();
        if let Some(copied) = (menu.run)(edit, window, cx) {
            self.flash_banner(copied.look(self.theme, self.lang).1.to_string(), cx);
        }
    }

    pub(super) fn view_text_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, gone) = self.exits.here.text_menu.shown()?;
        let (th, lang) = (self.theme, self.lang);
        let rows = menu.edits.iter().map(|&(edit, can)| {
            let (id, icon, label, keys) = match edit {
                Edit::Copy => ("text-menu-copy", "icons/copy.svg", tr(lang, "Copy", "复制"), "⌘C"),
                Edit::Cut => ("text-menu-cut", "icons/scissors.svg", tr(lang, "Cut", "剪切"), "⌘X"),
                Edit::Paste => {
                    ("text-menu-paste", "icons/clipboard.svg", tr(lang, "Paste", "粘贴"), "⌘V")
                }
                Edit::SelectAll => (
                    "text-menu-select-all",
                    "icons/text-select.svg",
                    tr(lang, "Select All", "全选"),
                    "⌘A",
                ),
            };
            let row = popover_menu_row(id, icon, label, false, th)
                .when(!can, |d| d.opacity(0.4))
                .child(div().text_size(px(12.0)).text_color(th.muted_fg).child(keys))
                .on_click(cx.listener(move |app, _, window, cx| app.choose_edit(edit, window, cx)));
            Inert::when(!can, row)
        });
        let app = cx.entity();
        let on_scroll = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |ev: &ScrollEvent, phase, _, cx| {
                    let by = ev.delta.pixel_delta(px(20.0));
                    // Two fingers that only rest on the trackpad scroll by nothing.
                    let moves = by.x.abs().max(by.y.abs()) >= px(1.0);
                    if phase == DispatchPhase::Capture && moves {
                        app.update(cx, |app, cx| app.close_text_menu(cx));
                    }
                });
            },
        );
        let card = context_menu("text-menu", 180.0, th)
            .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                app.close_text_menu(cx);
            }))
            .children(rows)
            .child(on_scroll.absolute().size_0());
        let card = come_and_go("text-menu-anim", gone, 4.0, card);
        Some(anchored().position(menu.at).child(card).into_any_element())
    }

    /// Says whether something was copied where the banner for it can't be seen: a dialog lies over it,
    /// or the composer it belongs to isn't there.
    pub(super) fn view_copied(&self) -> Option<AnyElement> {
        let (text, gone) = self.exits.here.banner.shown()?;
        let covered = self.active_modal != ActiveModal::None || self.viewer.is_some();
        let ended = self.active_pane().is_some_and(|pane| pane.ended.is_some());
        let no_composer =
            !self.topics.is_shown() && (ended || self.shown_surface() == ActiveSurface::Terminal);
        if !(covered || no_composer) {
            return None;
        }
        let th = self.theme;
        let looks = [Copied::Yes, Copied::No].map(|copied| copied.look(th, self.lang));
        let (icon, word, color) = looks.into_iter().find(|(_, word, _)| word == text)?;
        let note = floating(div().key("text-copied"), 9.0, th)
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .text_size(px(12.5))
            .text_color(th.fg)
            .child(svg_icon(icon, 12.5, color))
            .child(word);
        let note = div()
            .absolute()
            .top(px(60.0))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(come_and_go("text-copied-anim", gone, 4.0, note));
        Some(note.into_any_element())
    }
}
