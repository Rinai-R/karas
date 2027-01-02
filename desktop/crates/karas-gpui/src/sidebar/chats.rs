//! The sessions in the sidebar that are no bot's, by what they are at.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use gpui::{AnyElement, prelude::*};
use karas_core::herdr::HerdrPane;
use karas_core::system::i18n::tr;
use crate::command::Command;
use crate::sidebar::SidebarViewData;
use crate::sidebar::pane_row::{DraggedSession, PaneRowFlags, PaneRowKind, render_pane_row};
use crate::sidebar::panes::{pane_is_working, pane_needs_attention};
use crate::sidebar::section::{empty_hint, section_head, section_title, status_sublabel};
use crate::ui::glide::GlideList;
use crate::ui::mark::Key;
use crate::ui::theme::with_alpha;

pub(super) fn render_chats(
    data: &SidebarViewData<'_>,
    pane_matches: &impl Fn(&HerdrPane) -> bool,
    now_ms: i64,
    title_counts: &HashMap<String, usize>,
    pane_anchor: &impl Fn(&HerdrPane) -> Option<AnyElement>,
    scroll_children: &mut GlideList,
) {
    let (th, lang) = (data.theme, data.lang);
    let on_new_chats = data.cb.on_new_chat.clone();
    let on_drop_chats = data.cb.on_move_pane.clone();
    scroll_children.push(
        "chats-head",
        section_head(
            section_title(tr(lang, "Chats", "会话"), th),
            14.0,
            (
                "sb-chats-new-btn",
                tr(lang, "New session", "新建会话"),
                Some(Command::NewSession.shortcut()),
            ),
            data.dialog_open,
            th,
            move || on_new_chats(),
        )
        .key("sb-chats-head")
        .can_drop(|d, _, _| d.downcast_ref::<DraggedSession>().is_some_and(|d| d.owned))
        .drag_over::<DraggedSession>(move |s, _, _, _| s.bg(with_alpha(th.primary, 0.14)))
        .on_drop(move |d: &DraggedSession, _, _| on_drop_chats(d.pane_id.clone(), None))
        .into_any_element(),
    );

    let jump_map: HashMap<&str, usize> =
        data.numbered.iter().take(9).enumerate().map(|(i, p)| (p.id.as_str(), i + 1)).collect();

    let make_flags = |pane: &HerdrPane| -> PaneRowFlags {
        let is_active = data.active_pane_id == Some(pane.id.as_str());
        PaneRowFlags {
            active: is_active,
            indented: false,
            show_address_tag: title_counts
                .get(&pane.conversation_title())
                .copied()
                .unwrap_or(0)
                > 1,
            pinned: data.pinned_panes.contains(&pane.id),
            muted: data.muted_panes.contains(&pane.id),
            unread: data.unread_panes.contains(&pane.id),
            has_draft: !is_active && data.draft_panes.contains(&pane.id),
            jump_num: jump_map.get(pane.id.as_str()).copied(),
            owned: false,
        }
    };

    // Pinned section (always visible at top of Chats; blocked pinned panes still also show in Needs you).
    let mut pinned_list: Vec<&HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .filter(|p| {
            !data.partition.owned_panes.contains(&p.id)
                && data.pinned_panes.contains(&p.id)
                && pane_matches(p)
        })
        .collect();
    pinned_list.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
    let pinned_ids: HashSet<&str> = pinned_list.iter().map(|p| p.id.as_str()).collect();

    if !pinned_list.is_empty() {
        scroll_children
            .push("label-pinned", status_sublabel(tr(lang, "Pinned", "已置顶"), 6.0, th));
        for pane in &pinned_list {
            scroll_children.push(pane.id.clone(), render_pane_row(
                pane,
                None,
                PaneRowKind::of(pane),
                make_flags(pane),
                pane_anchor(pane),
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

    // Needs you (always prioritized at top after Pinned, matching Alma).
    let mut needs_you: Vec<&HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .filter(|p| {
            !data.partition.owned_panes.contains(&p.id)
                && pane_needs_attention(p)
                && !pinned_ids.contains(p.id.as_str())
                && pane_matches(p)
        })
        .collect();
    needs_you.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));
    let needs_ids: HashSet<&str> = needs_you.iter().map(|p| p.id.as_str()).collect();

    if !needs_you.is_empty() {
        scroll_children
            .push("label-needs-you", status_sublabel(tr(lang, "Needs you", "待处理"), 6.0, th));
        for pane in &needs_you {
            scroll_children.push(pane.id.clone(), render_pane_row(
                pane,
                None,
                PaneRowKind::NeedsYou,
                make_flags(pane),
                pane_anchor(pane),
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

    let mut rest: Vec<&HerdrPane> = data
        .snapshot
        .panes
        .iter()
        .filter(|p| {
            !data.partition.owned_panes.contains(&p.id)
                && !pinned_ids.contains(p.id.as_str())
                && !needs_ids.contains(p.id.as_str())
                && pane_matches(p)
        })
        .collect();
    rest.sort_by_key(|p| Reverse(p.last_active_ms));
    // What they do now isn't known.
    let (cut_off, known): (Vec<&HerdrPane>, Vec<_>) = rest.iter().partition(|p| p.cut_off.is_some());
    let (working, settled): (Vec<&HerdrPane>, Vec<_>) = known.into_iter().partition(|p| pane_is_working(p));
    for (key, label, kind, panes) in [
        ("label-working", tr(lang, "Working", "运行中"), PaneRowKind::Working, working),
        ("label-cut-off", tr(lang, "Cut off", "已断开"), PaneRowKind::Settled, cut_off),
        ("label-settled", tr(lang, "Settled", "已完成"), PaneRowKind::Settled, settled),
    ] {
        if !panes.is_empty() {
            scroll_children.push(key, status_sublabel(label, 10.0, th));
        }
        for pane in panes {
            scroll_children.push(pane.id.clone(), render_pane_row(
                pane,
                None,
                kind,
                make_flags(pane),
                pane_anchor(pane),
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

    if pinned_list.is_empty() && needs_you.is_empty() && rest.is_empty() {
        scroll_children.push(
            "empty",
            empty_hint(
                match &data.core {
                    Some(core) if !data.snapshot.online => core.text,
                    _ => tr(lang, "No conversations yet", "还没有会话"),
                },
                th,
            ),
        );
    }
}
