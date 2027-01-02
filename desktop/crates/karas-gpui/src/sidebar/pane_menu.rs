//! The menu a right click on a session brings up.

use gpui::{Div, SharedString, div, prelude::*, px};
use karas_core::system::i18n::tr;
use crate::sidebar::SidebarViewData;
use crate::ui::components::{context_menu, danger_menu_row, menu_sep, popover_menu_row, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::come_and_go;
use crate::ui::theme::with_alpha;

pub(super) fn render_pane_menu(data: &SidebarViewData<'_>, width: f32) -> Option<Div> {
    let (th, lang) = (data.theme, data.lang);
    data.exits.pane_menu.shown().map(|(menu, gone)| {
        let (pane, (cx_pos, cy_pos)) = (&menu.pane, menu.at);
        let pid_pin = pane.id.clone();
        let pid_mute = pane.id.clone();
        let pid_close = pane.id.clone();
        let folder_here = pane.local_folder().map(str::to_string);
        let cwd_copy = pane.cwd.clone();
        let (is_pinned, is_muted, is_unread) = (menu.pinned, menu.muted, menu.unread);
        let (on_unread, pid_unread) = (data.cb.on_toggle_unread.clone(), pane.id.clone());
        let on_pin = data.cb.on_toggle_pin_pane.clone();
        let on_mute = data.cb.on_toggle_mute_pane.clone();
        let on_reveal = data.cb.on_reveal_pane_folder.clone();
        let on_copy = data.cb.on_copy_pane_cwd.clone();
        let on_close = data.cb.on_close_pane.clone();
        let (on_archive, pid_archive) = (data.cb.on_archive_pane.clone(), pane.id.clone());
        // Only those of a bot are found again below it.
        let can_be_archived = menu.owner.is_some() && pane.ended.is_none();
        let (on_rename, pid_rename) = (data.cb.on_rename_pane.clone(), pane.id.clone());
        // Nothing keeps the name of one that has ended.
        let can_be_named = pane.ended.is_none();
        let (owned, owner) = (menu.owned, menu.owner.as_deref());
        let bot_rows: Vec<_> = data
            .bots
            .iter()
            .map(|bot| {
                let on_move = data.cb.on_move_pane.clone();
                let (pid, bot_id) = (pane.id.clone(), bot.id.clone());
                popover_menu_row(
                    SharedString::from(format!("sb-ctx-bot-{}", bot.id)),
                    "icons/bot.svg",
                    bot.name.clone(),
                    owner == Some(bot.id.as_str()),
                    th,
                )
                .flex_shrink_0()
                .on_click(move |_, _, _| on_move(pid.clone(), Some(bot_id.clone())))
            })
            .collect();
        let on_move_out = data.cb.on_move_pane.clone();
        let pid_out = pane.id.clone();

        let left = (cx_pos - 12.0).clamp(8.0, (width - 220.0).max(8.0));
        // Before anything was finished there is nothing to have read.
        let can_be_unread = pane.turns > 0 || is_unread;
        let menu_h = 116.0
            + if can_be_named { 31.0 } else { 0.0 }
            + if can_be_unread { 31.0 } else { 0.0 }
            + if pane.cwd.is_empty() { 0.0 } else { 41.0 }
            + if folder_here.is_some() { 31.0 } else { 0.0 }
            + if bot_rows.is_empty() { 0.0 } else { 36.0 + 30.0 * bot_rows.len().min(5) as f32 }
            + if owned { 31.0 } else { 0.0 }
            + if can_be_archived { 31.0 } else { 0.0 };
        // The sidebar cuts off what is below it, and has a gap above and below.
        let room = data.viewport_h - 2.0 * (data.cfg.pane_gap as f32).min(16.0);
        let top = (cy_pos - 8.0).min(room - menu_h - 8.0).max(48.0);
        let card = context_menu("sb-ctx-popover", 214.0, th)
            .child(
                popover_menu_row(
                    "sb-ctx-pin",
                    "icons/pin.svg",
                    if is_pinned {
                        tr(lang, "Unpin", "取消置顶")
                    } else {
                        tr(lang, "Pin to top", "置顶会话")
                    },
                    is_pinned,
                    th,
                )
                .on_click(move |_, _, _| on_pin(pid_pin.clone())),
            )
            .when(can_be_named, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-rename",
                        "icons/pencil.svg",
                        tr(lang, "Rename…", "改名…"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_rename(pid_rename.clone())),
                )
            })
            .when(can_be_unread, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-unread",
                        "icons/check-circle.svg",
                        if is_unread {
                            tr(lang, "Mark as read", "标为已读")
                        } else {
                            tr(lang, "Mark as unread", "标为未读")
                        },
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_unread(pid_unread.clone())),
                )
            })
            .child(
                popover_menu_row(
                    "sb-ctx-mute",
                    "icons/bell-off.svg",
                    if is_muted {
                        tr(lang, "Unmute notifications", "取消静音")
                    } else {
                        tr(lang, "Mute notifications", "静音通知")
                    },
                    is_muted,
                    th,
                )
                .on_click(move |_, _, _| on_mute(pid_mute.clone())),
            )
            .when(!cwd_copy.is_empty(), |d| {
                d.child(menu_sep(th))
                .children(folder_here.map(|folder| {
                    popover_menu_row(
                        "sb-ctx-reveal",
                        "icons/external-link.svg",
                        tr(lang, "Reveal in Finder", "在访达中显示"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_reveal(folder.clone()))
                }))
                .child(
                    popover_menu_row(
                        "sb-ctx-copy",
                        "icons/copy.svg",
                        tr(lang, "Copy folder path", "复制工作目录"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_copy(cwd_copy.clone())),
                )
            })
            .when(!bot_rows.is_empty(), |d| {
                d.child(menu_sep(th))
                .child(
                    div()
                        .px(px(9.0))
                        .pt(px(3.0))
                        .pb(px(3.0))
                        .text_size(px(11.0))
                        .text_color(with_alpha(th.muted_fg, 0.75))
                        .child(tr(lang, "Move to bot", "移到机器人")),
                )
                .child(
                    div()
                        .key("sb-ctx-bots")
                        .max_h(px(150.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(bot_rows),
                )
            })
            .when(owned, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-out",
                        "icons/message-square.svg",
                        tr(lang, "Move to Chats", "移回会话"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_move_out(pid_out.clone(), None)),
                )
            })
            .child(menu_sep(th))
            .when(can_be_archived, |d| {
                d.child(
                    popover_menu_row(
                        "sb-ctx-archive",
                        "icons/archive.svg",
                        tr(lang, "Archive", "归档"),
                        false,
                        th,
                    )
                    .on_click(move |_, _, _| on_archive(pid_archive.clone())),
                )
            })
            .child(
                danger_menu_row("sb-ctx-close", th)
                    .on_click(move |_, _, _| on_close(pid_close.clone()))
                    .child(svg_icon("icons/x.svg", 14.0, th.danger))
                    .child(tr(lang, "Close session", "关闭会话")),
            );
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .child(come_and_go("sb-ctx-pop-anim", gone, 4.0, card))
    })
}
