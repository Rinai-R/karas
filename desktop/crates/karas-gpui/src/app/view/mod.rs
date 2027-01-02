//! Draws the window: the cards side by side, what lies over them, and dragging their edges.

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, Context, ExternalPaths, ModifiersChangedEvent, MouseButton, MouseMoveEvent, MouseUpEvent,
    PlatformInput, Window, div, prelude::*,
};
use karas_core::system::config::ChatConfig;
use karas_core::system::i18n::tr;

use super::{KarasApp, app_callbacks};
use crate::chat::column::ColumnDrag;
use crate::chat::header::header_icon_btn;
use crate::chat::side_chat::SIDE_CHAT_W;
use crate::command::{Command, Run};
use crate::content::chat_selection::copy_selection;
use crate::inspector::web_page;
use crate::platform::{frame, keys};
use crate::platform::macos_chrome::{RELEASED, is_toolbar_copy};
use crate::sidebar::section::sidebar_icon_btn;
use crate::ui::backdrop::Panes;
use crate::ui::components::{InputCopy, InputPaste, floating};
use crate::ui::mark::Key;
use crate::ui::motion::{REVEAL_CLOSE, come_and_go, tooltip_view, with_fold};
use crate::ui::notice_bar::notice_bar;
use crate::ui::theme::KarasTheme;

mod chat;
mod dialogs;
mod panels;

/// Where the button that folds the sidebar is, right after the window's own.

impl KarasApp {
    /// Starts to change the width of the conversation, or with a double click puts it back.
    fn press_column_edge(
        &mut self,
        side: f32,
        x: f32,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if clicks == 2 {
            self.column_drag = None;
            self.mutate_config(window, cx, |c| c.chat.width = ChatConfig::default().width);
            return;
        }
        let room = self.chat_scroll_handle.bounds().size.width;
        self.column_drag = Some(ColumnDrag::new(side, x, room, self.cfg.chat.width));
        cx.notify();
    }

    /// The mouse was let go: what was resized stays as it is now.
    fn stop_resizing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comment_on_picked(window, cx);
        if std::mem::take(&mut self.resizing_sidebar) {
            let w = self.cfg.sidebar.width;
            self.mutate_config(window, cx, |c| c.sidebar.width = w);
        }
        if let Some(drag) = self.column_drag.take() {
            let w = self.cfg.chat.width;
            if w != drag.was {
                self.mutate_config(window, cx, |c| c.chat.width = w);
            }
            cx.notify();
        }
        self.resizing_inspector = false;
        self.resizing_split = false;
    }

    /// What is said while a dialog or a picture lies over the rest.
    fn view_notice_over(&self, on_close: Arc<dyn Fn() + 'static>) -> Option<AnyElement> {
        let (notice, gone) = self.exits.over.shown()?;
        let th = self.theme.plain(&self.cfg);
        let bar = notice_bar(notice, false, th, self.lang, on_close);
        let card = floating(div(), 9.0, th)
            .key("notice-over")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .max_w(gpui::px(560.0))
            .child(bar);
        // A dialog has its buttons at the bottom, and a picture at the top.
        let at_bottom = self.viewer.is_some();
        let place = div().absolute().left_0().right_0().px(gpui::px(16.0)).flex().justify_center();
        let place = match at_bottom {
            true => place.bottom(gpui::px(18.0)),
            false => place.top(gpui::px(10.0)),
        };
        Some(place.child(come_and_go("notice-over-anim", gone, 0.0, card)).into_any_element())
    }
}

impl Render for KarasApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let end = self.chat_scroll_handle.max_offset().y;
        let grew = std::mem::replace(&mut self.chat_end, end) != end;
        if self.chat_follow_until.get().is_some_and(|until| Instant::now() < until) {
            if self.chat_pinned_bottom {
                self.chat_scroll_handle.scroll_to_bottom();
                if grew {
                    self.chat_follow_until.set(Some(Instant::now() + REVEAL_CLOSE));
                }
            }
        } else {
            self.chat_follow_until.set(None);
        }
        self.show_review_draft(cx);
        self.keep_focus(window, cx);
        self.track_leaving(cx);
        let th = self.theme;
        let lang = self.lang;
        let e = cx.entity().clone();
        let acx = cx.to_async();
        let wh = window.window_handle();
        let cb_app = app_callbacks(&e, &acx);

        frame::measure((self.cfg.pane_gap as f32).min(16.0), window, cx);
        let sidebar_el = self.view_sidebar(window, cx);
        let header = self.view_header(wh, cx);
        let main_surface = self.view_main(window, cx);
        let insp_w = self.inspector_w(window);
        self.sync_browser(window, cx);
        let inspector_inner = self.view_files_panel(insp_w, wh, cx);
        let side_dock = self.render_side_dock(wh, cx);
        let topic_page = self.render_topics(wh, cx);
        let panel_shown = topic_page.is_none();
        let modals = self.view_dialogs(wh, window.viewport_size().height, cx);
        let viewer = self.view_picture(cx);
        let ext_err_banner = self.view_config_error(wh, cx);
        let over = self.view_notice_over(cb_app(Self::close_notice));
        let pane_gap = (self.cfg.pane_gap as f32).min(16.0);

        let mut root = div()
            .key("karas-root-window")
            .track_focus(&self.focus_handle)
            // Shortcuts that stop at a terminal need something else they count in.
            .key_context("Karas")
            .size_full()
            .relative()
            .flex()
            .flex_row()
            .text_color(th.fg)
            .on_key_down(cx.listener(Self::on_global_key_down))
            .on_action(cx.listener(|this, Run(command): &Run, window, cx| {
                this.run(*command, window, cx);
            }))
            // Wherever it is, also outside of the window.
            .capture_any_mouse_up(|up, _, _| {
                if up.button == MouseButton::Left {
                    RELEASED.set(Some(Instant::now()));
                }
            })
            .on_mouse_up_out(MouseButton::Left, |_, _, _| RELEASED.set(Some(Instant::now())))
            // Before a text field or the terminal gets it.
            .capture_action(|_: &InputCopy, _, cx| {
                if is_toolbar_copy() {
                    cx.stop_propagation();
                }
            })
            // Picked in the menu bar while no text field has the focus.
            .on_action(|_: &InputCopy, _, cx| {
                copy_selection(cx);
            })
            .on_action(cx.listener(|this, _: &InputPaste, window, cx| {
                this.paste_into_main_input(window, cx);
            }))
            // GPUI takes nothing to be under the mouse from a key press until the mouse moves, which
            // files dragged from another app don't count as: they would be dropped on nothing.
            .on_drag_move::<ExternalPaths>(|drag, window, cx| {
                if window.last_input_was_keyboard() {
                    let moved = PlatformInput::MouseMove(drag.event.clone());
                    window.defer(cx, move |window, cx| {
                        window.dispatch_event(moved, cx);
                    });
                }
            })
            .on_modifiers_changed(cx.listener(|this, ev: &ModifiersChangedEvent, _, cx| {
                let held = keys::is_held_alone(&ev.modifiers);
                if this.cmd_held != held {
                    this.cmd_held = held;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let menus = [&mut this.model_menu_open, &mut this.effort_menu_open];
                    let open = menus.into_iter().fold(false, |any, menu| std::mem::take(menu) || any);
                    let open = this.spaces.open.take().is_some() || open;
                    let open = this.scopes.menu.take().is_some() || open;
                    if this.sidebar_context_menu.take().is_some() || open {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if this.resizing_sidebar {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.resizing_sidebar = false;
                        return;
                    }
                    let gap = (this.cfg.pane_gap as f32).min(16.0);
                    let new_w = ((f32::from(ev.position.x) - gap).round() as u32).clamp(210, 380);
                    if this.cfg.sidebar.width != new_w {
                        this.cfg.sidebar.width = new_w;
                        cx.notify();
                    }
                } else if this.resizing_inspector {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.resizing_inspector = false;
                        return;
                    }
                    let win_w = f32::from(window.viewport_size().width);
                    let gap = (this.cfg.pane_gap as f32).min(16.0);
                    let new_w = win_w - gap - f32::from(ev.position.x);
                    if (this.inspector_width - new_w).abs() >= 1.0 {
                        this.inspector_width = new_w;
                        this.inspector_width = this.inspector_w(window);
                        cx.notify();
                    }
                } else if let Some(drag) = &this.column_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.stop_resizing(window, cx);
                        return;
                    }
                    let new_w = drag.width_at(f32::from(ev.position.x));
                    if this.cfg.chat.width != new_w {
                        this.cfg.chat.width = new_w;
                        cx.notify();
                    }
                } else if this.resizing_split {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.resizing_split = false;
                        return;
                    }
                    let win_w = f32::from(window.viewport_size().width);
                    let gap = (this.cfg.pane_gap as f32).min(16.0);
                    let left_offset = gap
                        + if this.sidebar_open {
                            (this.cfg.sidebar.width as f32).clamp(210.0, 380.0) + gap
                        } else {
                            0.0
                        };
                    let right_offset = gap
                        + if this.inspector_open {
                            this.inspector_w(window) + gap
                        } else {
                            0.0
                        }
                        + if this.side_open { SIDE_CHAT_W } else { 0.0 };
                    let avail = (win_w - left_offset - right_offset).max(200.0);
                    let next_ratio = ((f32::from(ev.position.x) - left_offset) / avail).clamp(0.28, 0.72);
                    if (this.split_ratio - next_ratio).abs() >= 0.004 {
                        this.split_ratio = next_ratio;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| this.stop_resizing(window, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| this.stop_resizing(window, cx)),
            );
        root = root.font_family(th.fonts.ui);
        if pane_gap > 0.0 {
            root = root.p(gpui::px(pane_gap));
        }
        // Next to the sidebar a header starts at `inset`, without it after the window's buttons
        // and the toggle.
        let sidebar_open = self.sidebar_open;
        let beside_toggle = move |header: gpui::Div, inset: f32| {
            with_fold("hdr-inset", sidebar_open, header, move |el, t| {
                let folded = frame::left() + 36.0;
                el.pl(gpui::px(folded + (inset - folded) * t))
            })
        };
        let panes = Panes::default();
        let (radius, border) = if pane_gap > 0.0 { (10.0, 1.0) } else { (0.0, 0.0) };
        self.sync_background(cx);
        let (sticker, picture) = match self.laid_background() {
            Some(laid) if laid.is_sticker() => (Some(laid), None),
            laid => (None, laid),
        };
        let sticker = sticker.map(|laid| laid.sticker(KarasTheme::main_cover(&self.cfg)));
        let backdrop =
            panes.backdrop(th.ground_fill(&self.cfg), th.main_fill(&self.cfg), radius, picture);
        let card = move |d: gpui::Div| {
            panes.add(d, border).when(pane_gap > 0.0, |d| {
                d.rounded(gpui::px(radius))
                    .border_1()
                    .border_color(th.border)
                    .overflow_hidden()
            })
        };
        // The card at the right has the window's buttons above it.
        let beside_buttons = if panel_shown && self.inspector_open { 14.0 } else { 14.0 + frame::right() };
        let main_pane = card(div().flex_1().min_w_0().h_full().flex().flex_col())
            .map(|d| match topic_page {
                Some((topic_header, page)) => d
                    .child(beside_toggle(topic_header.pr(gpui::px(14.0 + frame::right())), 18.0))
                    .child(div().flex_1().min_h_0().w_full().flex().child(page)),
                None => d.child(beside_toggle(header.pr(gpui::px(beside_buttons)), 14.0)).child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_row()
                        .child(main_surface)
                        .child(side_dock),
                ),
            });

        let sb_w = (self.cfg.sidebar.width as f32).clamp(210.0, 380.0);
        let sidebar = div()
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            // As far from the edge as what is in the main pane, which has a border.
            .child(sidebar_el.when(pane_gap > 0.0, |d| {
                d.border_1().border_color(gpui::transparent_black())
            }));
        let sidebar = with_fold("sb-collapse-spring", self.sidebar_open, sidebar, move |el, t| {
            el.w(gpui::px(sb_w * t)).mr(gpui::px(pane_gap * t)).opacity(t.sqrt())
        });
        // It stays where it is while everything else moves.
        // One text for both ways: the tooltip stays open through a click.
        let tip = tr(lang, "Toggle sidebar", "切换侧边栏");
        let toggle = cb_app(|a, cx| {
            a.sidebar_open = !a.sidebar_open;
            cx.notify();
        });
        let sidebar_toggle = div()
            .absolute()
            .left(gpui::px(pane_gap + border + frame::left()))
            .top(gpui::px(pane_gap + border + 8.0))
            .occlude()
            .child(
                sidebar_icon_btn("sb-toggle-btn", "icons/panel-left.svg", false, th)
                    .tooltip(tooltip_view(tip, Some(Command::Sidebar.shortcut()), th))
                    .on_click(move |_, _, _| toggle()),
            );
        // A card of its own beside the conversation, with its button in the same corner whether it
        // is there or not.
        let panel = panel_shown.then(|| {
            // Without a gap between the cards a line has to do.
            let inner = inspector_inner
                .when(pane_gap == 0.0, |d| d.border_l_1().border_color(th.divider));
            let panel = div().h_full().flex_shrink_0().overflow_hidden().child(card(inner));
            with_fold("insp-collapse-spring", self.inspector_open, panel, move |el, t| {
                el.w(gpui::px(insp_w * t)).ml(gpui::px(pane_gap * t)).opacity(t.sqrt())
            })
        });
        let panel_toggle = panel_shown.then(|| {
            let toggle = cb_app(|a, cx| {
                a.inspector_open = !a.inspector_open;
                if a.inspector_open {
                    a.refresh_inspector(cx);
                }
                cx.notify();
            });
            let changed = self.inspector_snap.change_count() > 0;
            let tip = if web_page::IS_THERE {
                tr(lang, "Changes, files and browser", "改动、文件与浏览器")
            } else {
                tr(lang, "Changes and files", "改动与文件")
            };
            div()
                .absolute()
                .right(gpui::px(pane_gap + border + 14.0 + frame::right()))
                .top(gpui::px(pane_gap + border + 8.0))
                .occlude()
                .child(
                    header_icon_btn(
                        "hdr-insp-toggle",
                        "icons/panel-right.svg",
                        self.inspector_open,
                        changed,
                        th,
                    )
                    .tooltip(tooltip_view(tip, Some(Command::Panel.shortcut()), th))
                    .on_click(move |_, _, _| toggle()),
                )
        });

        let app = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut gpui::App| {
            let may = app.update(cx, |app, cx| app.may_quit(window, cx));
            if may.unwrap_or(true) {
                cx.quit();
            }
        };
        root.child(backdrop)
        .children(sticker)
        .child(sidebar)
        .child(main_pane)
        .children(panel)
        .child(sidebar_toggle)
        .children(panel_toggle)
        .children(self.view_space_menu(window, cx))
        .children(ext_err_banner)
        .children(modals)
        .children(viewer)
        .children(over)
        .children(self.view_text_menu(cx))
        .children(frame::view(th, window, cx, close))
    }
}
