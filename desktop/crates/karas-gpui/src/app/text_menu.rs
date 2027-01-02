//! The menu a right click opens on text: what is selected, a text field, or the terminal.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, DispatchPhase, Pixels, Point, ScrollEvent, Window, anchored, canvas,
    div, prelude::*, px,
};
use karas_core::system::i18n::{Trouble, tr};

use super::KarasApp;
use super::telling::About;
use crate::command::Command;
use crate::platform::keys;
use crate::platform::macos_chrome::is_toolbar_copy;
use crate::ui::components::{context_menu, popover_menu_row};
use crate::ui::copy_button::Copied;
use crate::ui::motion::{Inert, come_and_go};

const NOT_TAKEN: Trouble = Trouble("the clipboard didn't take it", "剪贴板没有接受");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
    SelectAll,
    /// On a part of a reply, if that is what is selected.
    Note,
    Quote,
    /// Without a selection.
    QuoteScreen,
    SideChat,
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
        let run = Box::new(run);
        window.defer(cx, move |window, cx| {
            let Some(app) = window.root::<KarasApp>().flatten() else { return };
            app.update(cx, |app, cx| {
                let writes = app.can_quote_terminal();
                let notes = edits.iter().any(|(edit, _)| *edit == Edit::Note) && app.selected_passage().is_some();
                let can = |edit: &Edit| match edit {
                    Edit::Note => notes,
                    Edit::Quote | Edit::QuoteScreen => writes,
                    _ => true,
                };
                let edits = edits.into_iter().filter(|(edit, _)| can(edit)).collect();
                app.sidebar_context_menu = None;
                app.text_menu = Some(Rc::new(Self { at, edits, run }));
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
        match edit {
            Edit::Quote | Edit::QuoteScreen => return self.quote_terminal(window, cx),
            Edit::SideChat => return self.ask_about_terminal(window, cx),
            Edit::Note => return self.note_selection(window, cx),
            _ => {}
        }
        match (menu.run)(edit, window, cx) {
            Some(Copied::Yes) => {
                self.settle(&About::Copying, cx);
                self.flash_banner(tr(self.lang, "Copied", "已复制").to_string(), cx);
            }
            Some(Copied::No) => {
                let failed = tr(self.lang, "Not copied", "没有复制");
                self.show_error(About::Copying, failed, &NOT_TAKEN.into(), cx);
            }
            None => {}
        }
    }

    pub(super) fn view_text_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (menu, gone) = self.exits.here.text_menu.shown()?;
        let (th, lang) = (self.theme, self.lang);
        let rows = menu.edits.iter().map(|&(edit, can)| {
            let (id, icon, label, hint) = match edit {
                Edit::Copy => ("text-menu-copy", "icons/copy.svg", tr(lang, "Copy", "复制"), keys::on_mac_or_else("⌘C", "Ctrl+C")),
                Edit::Cut => ("text-menu-cut", "icons/scissors.svg", tr(lang, "Cut", "剪切"), keys::on_mac_or_else("⌘X", "Ctrl+X")),
                Edit::Paste => {
                    ("text-menu-paste", "icons/clipboard.svg", tr(lang, "Paste", "粘贴"), keys::on_mac_or_else("⌘V", "Ctrl+V"))
                }
                Edit::SelectAll => (
                    "text-menu-select-all",
                    "icons/text-select.svg",
                    tr(lang, "Select All", "全选"),
                    keys::on_mac_or_else("⌘A", "Ctrl+A"),
                ),
                Edit::Note => (
                    "text-menu-note",
                    "icons/pencil.svg",
                    tr(lang, "Note", "批注"),
                    Command::Note.shortcut(),
                ),
                Edit::Quote => (
                    "text-menu-quote",
                    "icons/quote.svg",
                    tr(lang, "Quote", "引用"),
                    Command::Quote.shortcut(),
                ),
                Edit::QuoteScreen => (
                    "text-menu-quote",
                    "icons/quote.svg",
                    tr(lang, "Quote Screen", "引用屏幕"),
                    Command::Quote.shortcut(),
                ),
                Edit::SideChat => (
                    "text-menu-side-chat",
                    "icons/columns-2.svg",
                    tr(lang, "Side Chat", "侧聊"),
                    Command::SideChat.shortcut(),
                ),
            };
            let row = popover_menu_row(id, icon, label, false, th)
                .when(!can, |d| d.opacity(0.4))
                .child(div().text_size(px(12.0)).text_color(th.muted_fg).child(hint))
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
}
