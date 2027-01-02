//! The bots in the sidebar, each with its sessions and topics below it.

use std::cmp::Reverse;
use std::collections::HashMap;

use gpui::{AnyElement, CursorStyle, FontWeight, SharedString, div, hsla, prelude::*, px};
use karas_core::bots::topic::Topic;
use karas_core::bots::workspace::KarasBot;
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::tr;
use crate::sidebar::SidebarViewData;
use crate::sidebar::pane_row::{
    DraggedSession, PANE_ROW_H, PaneRowFlags, PaneRowKind, render_pane_row,
};
use crate::sidebar::panes::{is_in_view, pane_is_working, pane_needs_attention};
use crate::sidebar::section::{
    archived_row, empty_hint, section_head, section_title, status_sublabel,
};
use crate::sidebar::topic_row::render_topic_row;
use crate::ui::avatar::render_bot_avatar;
use crate::ui::components::{status_dot, svg_icon};
use crate::ui::glide::GlideList;
use crate::ui::mark::Key;
use crate::ui::motion::{Exit, HoverFade, detail_tooltip_view, rotating_chevron};
use crate::ui::status::{Status, status_mark};
use crate::ui::theme::with_alpha;

const BOT_ROW_H: f32 = 34.0;

/// The bots, and the topics no bot leads. Returns how high the row of what is open is.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_bots(
    data: &SidebarViewData<'_>,
    q: &str,
    pane_matches: &impl Fn(&HerdrPane) -> bool,
    now_ms: i64,
    title_counts: &HashMap<String, usize>,
    row_anchor: &impl Fn(bool) -> Option<AnyElement>,
    pane_anchor: &impl Fn(&HerdrPane) -> Option<AnyElement>,
    scroll_children: &mut GlideList,
) -> f32 {
    let (th, lang) = (data.theme, data.lang);
    let pane_map: HashMap<&str, &HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    let on_toggle_bots = data.cb.on_toggle_bots_section.clone();
    let on_new_bot = data.cb.on_new_bot.clone();
    let mut topics: Vec<&Topic> = data
        .topics
        .iter()
        .copied()
        .filter(|t| !t.archived || data.active_topic == Some(t.id.as_str()))
        .collect();
    topics.sort_by_key(|t| Reverse(t.updated));
    let topic_fits = |t: &Topic| t.title.to_lowercase().contains(&q);
    let topics_of = |bot: &str| {
        let led = topics.iter().filter(|t| t.leader().is_some_and(|m| m.bot == bot));
        led.copied().collect::<Vec<&Topic>>()
    };
    // The sessions of its members, but for the bots: those show on their own rows.
    let topic_panes = |t: &Topic| -> Vec<&HerdrPane> {
        let members = t.members.iter().filter(|m| m.bot.is_empty() && !m.address.is_empty());
        members
            .filter_map(|m| data.snapshot.panes.iter().find(|p| p.address == m.address))
            .collect()
    };
    let topic_unread =
        |t: &Topic| data.active_topic != Some(t.id.as_str()) && t.latest > t.read;
    let topic_row = |t: &Topic, indented: bool, folds: bool| {
        let active = data.active_topic == Some(t.id.as_str());
        let has_draft = data.draft_panes.contains(&format!("topic:{}", t.id));
        let (panes, unread) = (topic_panes(t), topic_unread(t));
        let on_open = data.cb.on_topic.clone();
        let anchor = row_anchor(active && !folds);
        render_topic_row(t, &panes, active, unread, has_draft, indented, anchor, lang, th, on_open)
    };
    let is_found = |pane: &HerdrPane| !q.is_empty() && pane_matches(pane);
    let workers_of = |bot: &str| {
        let ids = data.partition.worker_panes_by_bot.get(bot).into_iter().flatten();
        ids.filter_map(|id| pane_map.get(id.as_str()).copied())
            .filter(|p| is_in_view(p, data.selected_workspace, data.partition))
            .collect::<Vec<&HerdrPane>>()
    };
    let main_of = |bot: &str| {
        data.partition.home_pane_by_bot.get(bot).and_then(|id| pane_map.get(id.as_str())).copied()
    };
    // Whether a search finds something of the bot's other than its name.
    let holds_found = |bot: &str| {
        !q.is_empty()
            && (main_of(bot).into_iter().chain(workers_of(bot)).any(is_found)
                || topics_of(bot).into_iter().any(topic_fits))
    };
    let is_named = |b: &KarasBot| b.name.to_lowercase().contains(q);
    let visible_bots: Vec<&KarasBot> =
        data.bots.iter().filter(|b| is_named(b) || holds_found(&b.id)).collect();

    // While all bots are folded, their heading tells that one of their sessions waits.
    let mut folded = data.bots.iter().filter(|_| data.bots_collapsed).flat_map(|b| {
        let in_topics = topics_of(&b.id).into_iter().flat_map(topic_panes);
        main_of(&b.id).into_iter().chain(workers_of(&b.id)).chain(in_topics)
    });
    let waits = folded.find(|p| pane_needs_attention(p)).map(|p| {
        let status = if p.error.is_empty() { Status::Ask } else { Status::Failed };
        status_mark("sb-bots-at", status, 14.0, th)
    });
    scroll_children.push(
        "bots-head",
        section_head(
            section_title(tr(lang, "Bots", "机器人"), th)
                .key("sb-bots-toggle")
                .flex()
                .items_center()
                .gap(px(4.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.text_color(th.fg))
                .active(|s| s.opacity(0.70))
                .on_click(move |_, _, _| on_toggle_bots())
                .child(rotating_chevron(
                    "sb-bots-chev",
                    !data.bots_collapsed,
                    10.5,
                    with_alpha(th.muted_fg, 0.52),
                ))
                .children(waits),
            6.0,
            ("sb-new-bot-btn", tr(lang, "New bot", "新建机器人"), None),
            data.dialog_open,
            th,
            move || on_new_bot(),
        )
        .into_any_element(),
    );

    let mut pill_h = PANE_ROW_H;
    let bots_shown = data.exits.bots.shown().map(|(_, folds)| folds);
    if let Some(bots_fold) = bots_shown.filter(|_| visible_bots.is_empty() && q.is_empty()) {
        let hint = empty_hint(tr(lang, "No bots yet", "还没有机器人"), th);
        scroll_children.push_or_fold("bots-empty", bots_fold, hint);
    }
    for bot in visible_bots {
        // What a search finds shows, though all bots are folded.
        let bots_fold = match bots_shown {
            _ if holds_found(&bot.id) => false,
            Some(folds) => folds,
            None => continue,
        };
        let bot_id = bot.id.clone();
        let bot_id_edit = bot.id.clone();
        let bot_id_exp = bot.id.clone();
        let bot_id_worker = bot.id.clone();
        let grp_name = SharedString::from(format!("sb-bot-grp-{}", bot.id));
        let grp_worker = grp_name.clone();
        let grp_edit = grp_name.clone();
        let grp_trailing = grp_name.clone();
        let grp_status = grp_name.clone();
        let is_active = data.active_bot_id == Some(bot.id.as_str());
        // Of a bot that a search doesn't find by its name, only what fits is listed.
        let below = data.exits.bot_rows.get(&bot.id).and_then(Exit::shown).filter(|_| is_named(bot));
        let mut workers = workers_of(&bot.id);
        // The core's time only changes with the state, so one at work stays where it is.
        workers.sort_by_key(|p| (PaneRowKind::of(p), Reverse(p.last_active_ms)));
        let own_topics = topics_of(&bot.id);
        let count = workers.len() + own_topics.len();
        let archived = data.archived.get(&bot.id).copied().unwrap_or(0);
        let folds_out = count + archived > 0;
        let expanded = data.expanded_bots.contains(&bot.id);
        // What a folded bot's workers and topics are up to shows on the bot itself.
        let shown_workers: &[&HerdrPane] = if expanded { &[] } else { &workers };
        let folded_topics: &[&Topic] = if expanded { &[] } else { &own_topics };
        let own: Vec<&HerdrPane> = main_of(&bot.id)
            .into_iter()
            .chain(shown_workers.iter().copied())
            .chain(folded_topics.iter().flat_map(|t| topic_panes(t)))
            .collect();
        let mark = |status| {
            status_mark(format!("sb-bot-at-{}", bot.id), status, 14.0, th).into_any_element()
        };
        let status: Option<(&'static str, AnyElement)> =
            if let Some(p) = own.iter().find(|p| pane_needs_attention(p)) {
                Some(if p.error.is_empty() {
                    (tr(lang, "Needs you", "待处理"), mark(Status::Ask))
                } else {
                    (tr(lang, "Error", "出错"), mark(Status::Failed))
                })
            } else if own.iter().any(|p| pane_is_working(p)) {
                Some((tr(lang, "Working", "运行中"), mark(Status::Work)))
            } else if own.iter().any(|p| data.unread_panes.contains(&p.id)) {
                Some((tr(lang, "Finished", "已完成"), mark(Status::Done)))
            } else if folded_topics.iter().any(|t| topic_unread(t)) {
                Some((tr(lang, "New posts", "有新消息"), status_dot(th.primary, 6.0).into_any_element()))
            } else {
                None
            };
        let status_label = status.as_ref().map(|(label, _)| SharedString::from(*label));
        let on_sel_bot = data.cb.on_select_bot.clone();
        let on_edit_bot = data.cb.on_edit_bot.clone();
        let on_exp_bot = data.cb.on_toggle_bot_expand.clone();
        let on_new_worker = data.cb.on_new_bot_worker.clone();
        let on_drop_session = data.cb.on_move_pane.clone();
        let bot_id_drop = bot.id.clone();

        let anchor = row_anchor(is_active && !bots_fold);
        if anchor.is_some() {
            pill_h = BOT_ROW_H;
        }
        scroll_children.push_or_fold(
            format!("bot-{}", bot.id),
            bots_fold,
            div()
                .key(SharedString::from(format!("sb-bot-{}", bot.id)))
                .group(grp_name)
                .mx(px(8.0))
                .h(px(BOT_ROW_H))
                .px(px(8.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .cursor(CursorStyle::PointingHand)
                .relative()
                .bg(if is_active && anchor.is_none() {
                    th.selected
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                })
                .when(!is_active, |d| {
                    d.child(HoverFade::new(
                        SharedString::from(format!("sb-bot-hover-{}", bot.id)),
                        th.hover,
                        8.0,
                    ))
                })
                .drag_over::<DraggedSession>(move |s, _, _, _| {
                    s.bg(with_alpha(th.primary, 0.20))
                })
                .on_drop(move |d: &DraggedSession, _, _| {
                    on_drop_session(d.pane_id.clone(), Some(bot_id_drop.clone()))
                })
                .children(anchor)
                .active(|s| s.opacity(0.74))
                .on_click(move |_, _, _| on_sel_bot(bot_id.clone()))
                // Else it would come up over the bot's editor.
                .when(!data.dialog_open, |d| {
                    d.tooltip(detail_tooltip_view(bot.name.clone().into(), status_label, th))
                })
                .child(
                    div()
                        .w(px(20.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(render_bot_avatar(bot, 20.0, th)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.5))
                        .font_weight(if is_active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_active {
                            th.fg
                        } else {
                            with_alpha(th.fg, 0.80)
                        })
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(bot.name.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .key(SharedString::from(format!("sb-bot-trailing-{}", bot.id)))
                                .relative()
                                .h(px(20.0))
                                .flex()
                                .items_center()
                                .justify_end()
                                // As wide as the actions that take the status's place, so
                                // the name ends before them.
                                .group_hover(grp_trailing, |s| s.min_w(px(41.0)))
                                .when_some(status, |d, (_, mark)| {
                                    d.child(
                                        div()
                                            .key(SharedString::from(format!("sb-bot-status-{}", bot.id)))
                                            .flex_shrink_0()
                                            .group_hover(grp_status, |s| s.opacity(0.0))
                                            .child(mark),
                                    )
                                })
                                .child(
                                    div()
                                        .absolute()
                                        // At the end of the row, their icons line up with
                                        // what ends the others.
                                        .right(px(if folds_out { 0.0 } else { -4.0 }))
                                        .flex()
                                        .items_center()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .key(SharedString::from(format!("sb-bot-neww-{}", bot.id)))
                                                .size(px(20.0))
                                                .rounded(px(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .opacity(0.0)
                                                .group_hover(grp_worker, |s| s.opacity(0.78))
                                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    on_new_worker(bot_id_worker.clone());
                                                })
                                                .child(svg_icon("icons/plus.svg", 11.5, th.muted_fg)),
                                        )
                                        .child(
                                            div()
                                                .key(SharedString::from(format!("sb-bot-edit-{}", bot.id)))
                                                .size(px(20.0))
                                                .rounded(px(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .opacity(0.0)
                                                .group_hover(grp_edit, |s| s.opacity(0.78))
                                                .hover(move |s| s.opacity(1.0).bg(th.hover))
                                                .on_click(move |_, _, cx| {
                                                    cx.stop_propagation();
                                                    on_edit_bot(bot_id_edit.clone());
                                                })
                                                .child(svg_icon("icons/pencil.svg", 11.5, th.muted_fg)),
                                        ),
                                ),
                        )
                        .when(folds_out, |d| {
                            d.child(
                                div()
                                    .key(SharedString::from(format!("sb-bot-exp-{}", bot.id)))
                                    .pl(px(5.0))
                                    .h(px(20.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(3.0))
                                    .hover(move |s| s.bg(th.hover))
                                    .active(|s| s.opacity(0.70))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        on_exp_bot(bot_id_exp.clone());
                                    })
                                    .when(count > 0, |d| {
                                        d.child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_family(th.fonts.mono)
                                                .text_color(with_alpha(th.muted_fg, 0.65))
                                                .child(format!("{count}")),
                                        )
                                    })
                                    .child(rotating_chevron(
                                        SharedString::from(format!("sb-bot-chev-{}", bot.id)),
                                        expanded,
                                        10.5,
                                        with_alpha(th.muted_fg, 0.65),
                                    )),
                            )
                        }),
                )
                .into_any_element(),
        );

        // A search also finds the sessions and topics of a folded bot.
        for wp in workers {
            let found = is_found(wp);
            if below.is_some() || found {
                let folds = bots_fold || !expanded && !found;
                let is_w_active = data.active_pane_id == Some(wp.id.as_str());
                let show_addr = title_counts
                    .get(&wp.conversation_title())
                    .copied()
                    .unwrap_or(0)
                    > 1;
                let kept_by = data.kept_by.get(&wp.address).map(|what| {
                    format!("{}{}", tr(lang, "Not archived: ", "没有归档："), what.in_lang(lang))
                });
                scroll_children.push_or_fold(wp.id.clone(), folds, render_pane_row(
                    wp,
                    kept_by,
                    PaneRowKind::of(wp),
                    PaneRowFlags {
                        active: is_w_active,
                        indented: true,
                        show_address_tag: show_addr,
                        pinned: data.pinned_panes.contains(&wp.id),
                        muted: data.muted_panes.contains(&wp.id),
                        unread: data.unread_panes.contains(&wp.id),
                        has_draft: !is_w_active && data.draft_panes.contains(&wp.id),
                        jump_num: None,
                        owned: true,
                    },
                    if folds { None } else { pane_anchor(wp) },
                    now_ms,
                    lang,
                    th,
                    data.cb.on_select_pane.clone(),
                    data.cb.on_toggle_pin_pane.clone(),
                    data.cb.on_toggle_mute_pane.clone(),
                    data.cb.on_open_pane_context.clone(),
                    data.cb.on_close_pane.clone(),
                ));
            }
        }
        for topic in own_topics {
            let found = !q.is_empty() && topic_fits(topic);
            if below.is_some() || found {
                let folds = bots_fold || !expanded && !found;
                let row = topic_row(topic, true, folds);
                scroll_children.push_or_fold(format!("topic-{}", topic.id), folds, row);
            }
        }
        if let Some((_, folds)) = below.filter(|_| archived > 0) {
            let is_open = data.open_archived == Some(bot.id.as_str());
            let on_list = data.cb.on_list_archived.clone();
            scroll_children.push_or_fold(
                format!("archived-{}", bot.id),
                folds || bots_fold,
                archived_row(&bot.id, archived, is_open, lang, th, on_list),
            );
        }
    }

    // From before bots had to lead them, or the bot was deleted.
    let known = |t: &Topic| t.leader().is_some_and(|m| data.bots.iter().any(|b| b.id == m.bot));
    let mut left = topics.iter().filter(|t| !known(t) && topic_fits(t)).peekable();
    if left.peek().is_some() {
        let label = tr(lang, "Topics without a bot", "没有机器人的话题");
        scroll_children.push("topics-head", status_sublabel(label, 10.0, th));
    }
    for topic in left {
        scroll_children.push(format!("topic-{}", topic.id), topic_row(topic, false, false));
    }
    pill_h
}
