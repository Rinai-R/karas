//! What sessions are up to, whose they are, and their order.

use std::cmp::Reverse;

use chrono::TimeZone;
use karas_core::bots::workspace::BotPartition;
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
use karas_core::system::i18n::{Lang, tr};
use karas_core::work::{Off, Why};
use crate::sidebar::pane_row::PaneRowKind;

pub fn pane_needs_attention(pane: &HerdrPane) -> bool {
    pane.needs_attention()
}

/// It is at work, or waits for what it left running in the background.
pub fn pane_is_working(pane: &HerdrPane) -> bool {
    !pane_needs_attention(pane) && (pane.is_working() || pane.background > 0)
}

/// The bot itself is at work in it, so it is in no workspace.
pub fn is_main_session(pane: &HerdrPane, partition: &BotPartition) -> bool {
    partition.home_pane_by_bot.values().any(|id| *id == pane.id)
}

/// Whether the sidebar shows a session while the workspace `selected` is, or all are.
pub fn is_in_view(pane: &HerdrPane, selected: Option<&str>, partition: &BotPartition) -> bool {
    selected.is_none_or(|name| {
        !is_main_session(pane, partition) && workspace_label_for_pane(pane) == name
    })
}

/// The chats as the sidebar lists them, for `Cmd+1..9`: first those that need the user, then those
/// at work, then the rest, each newest first. What is below a bot or in a topic is no chat.
///
/// Only those in the workspace `selected`, if one is.
pub fn ordered_quick_jump_panes<'a>(
    snapshot: &'a HerdrSnapshot,
    partition: &BotPartition,
    selected: Option<&str>,
) -> Vec<&'a HerdrPane> {
    by_urgency(snapshot.panes.iter().filter(|p| {
        !partition.owned_panes.contains(&p.id) && is_in_view(p, selected, partition)
    }))
}

/// The chats, and whatever else needs the user wherever the sidebar lists it.
pub fn chats_and_waiting<'a>(
    snapshot: &'a HerdrSnapshot,
    partition: &BotPartition,
) -> Vec<&'a HerdrPane> {
    by_urgency(snapshot.panes.iter().filter(|p| {
        !partition.owned_panes.contains(&p.id) || pane_needs_attention(p)
    }))
}

fn by_urgency<'a>(panes: impl Iterator<Item = &'a HerdrPane>) -> Vec<&'a HerdrPane> {
    let mut panes: Vec<&HerdrPane> = panes.collect();
    panes.sort_by_key(|p| (PaneRowKind::of(p), Reverse(p.last_active_ms)));
    panes
}

pub fn workspace_label_for_pane(pane: &HerdrPane) -> String {
    if !pane.workspace_label.trim().is_empty() {
        pane.workspace_label.clone()
    } else if !pane.cwd.is_empty() {
        std::path::Path::new(&pane.cwd)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| pane.cwd.clone())
    } else {
        "Workspace".to_string()
    }
}

pub fn format_relative_time<Z: TimeZone>(ts_ms: i64, now_ms: i64, zone: &Z, lang: Lang) -> String
where
    Z::Offset: std::fmt::Display,
{
    let Some(at) = zone.timestamp_millis_opt(ts_ms).single().filter(|_| ts_ms > 0) else {
        return String::new();
    };
    let diff_secs = ((now_ms - ts_ms) / 1000).max(0);
    if diff_secs < 60 {
        tr(lang, "Now", "刚刚").to_string()
    } else if diff_secs < 3600 {
        format!("{}m", diff_secs / 60)
    } else if diff_secs < 86_400 {
        at.format(tr(lang, "%-I:%M %p", "%H:%M")).to_string()
    } else if diff_secs < 172_800 {
        tr(lang, "Yesterday", "昨天").to_string()
    } else {
        format!("{}d", diff_secs / 86_400)
    }
}

/// Since when a session is cut off, or what has to be done about it, as its row says it. `far`: it is
/// worked with through the Karas there.
pub fn cut_off_label(off: &Off, far: bool, now_ms: i64, lang: Lang) -> String {
    match off.why {
        Why::NeedsLogin if far => return tr(lang, "Pairing expired", "配对已失效").to_string(),
        Why::NeedsLogin => return tr(lang, "Log in again", "要重新登录").to_string(),
        Why::NeedsUpdate => return tr(lang, "Needs an update", "要更新").to_string(),
        Why::Lost(_) => {}
    }
    match (ago(off.since_ms, now_ms, lang), lang) {
        (None, _) => tr(lang, "Just cut off", "刚刚断开").to_string(),
        (Some(ago), Lang::Zh) => format!("{ago}前断开"),
        (Some(ago), Lang::En) => format!("Cut off {ago} ago"),
    }
}

/// `3 min`, or `None` for less than one.
pub fn ago(since_ms: i64, now_ms: i64, lang: Lang) -> Option<String> {
    let minutes = (now_ms - since_ms).max(0) / 60_000;
    Some(match minutes {
        0 => return None,
        1..60 => format!("{minutes} {}", tr(lang, "min", "分钟")),
        60..1440 => format!("{} {}", minutes / 60, tr(lang, "h", "小时")),
        _ => format!("{} {}", minutes / 1440, tr(lang, "d", "天")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_pane(id: &str, title: &str, status: &str, blocked: &str, ts: i64) -> HerdrPane {
        HerdrPane {
            id: id.to_string(),
            address: id.to_string(),
            title: title.to_string(),
            status: status.to_string(),
            blocked_kind: blocked.to_string(),
            last_active_ms: ts,
            ..Default::default()
        }
    }

    #[test]
    fn quick_jump_orders_needs_you_then_working_then_settled() {
        let snap = HerdrSnapshot {
            online: true,
            panes: vec![
                mk_pane("t1", "idle-recent", "idle", "", 900),
                mk_pane("t2", "blocked-old", "blocked", "approval", 500),
                mk_pane("t3", "waiting-newer", "waiting", "question", 700),
                mk_pane("t4", "working-mid", "working", "", 600),
            ],
            ..Default::default()
        };
        let ordered = ordered_quick_jump_panes(&snap, &BotPartition::default(), None);
        let ids: Vec<&str> = ordered.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["t3", "t2", "t4", "t1"]);
    }

    #[test]
    fn times_of_the_last_day_are_shown_by_the_local_clock() {
        let shown = |raw: &str, lang| {
            let at = chrono::DateTime::parse_from_rfc3339(raw).unwrap();
            let ts = at.timestamp_millis();
            format_relative_time(ts, ts + 2 * 3_600_000, at.offset(), lang)
        };
        assert_eq!(shown("2026-12-27T17:42:18+08:00", Lang::Zh), "17:42");
        assert_eq!(shown("2026-12-27T17:42:18+08:00", Lang::En), "5:42 PM");
        assert_eq!(shown("2026-12-27T00:05:00-05:00", Lang::Zh), "00:05");
        assert_eq!(shown("2026-12-27T00:05:00-05:00", Lang::En), "12:05 AM");
        assert_eq!(shown("2026-12-27T12:30:00+05:30", Lang::En), "12:30 PM");
    }

    #[test]
    fn needs_attention_detects_blocked_kind_and_waiting_status() {
        assert!(pane_needs_attention(&mk_pane("a", "x", "idle", "approval", 1)));
        assert!(pane_needs_attention(&mk_pane("b", "x", "waiting", "", 1)));
        assert!(pane_needs_attention(&mk_pane("c", "x", "blocked", "", 1)));
        assert!(!pane_needs_attention(&mk_pane("d", "x", "working", "", 1)));
        assert!(!pane_needs_attention(&mk_pane("e", "x", "idle", "", 1)));
        let mut failed = mk_pane("f", "x", "done", "", 1);
        failed.error = "connection lost".into();
        assert!(pane_needs_attention(&failed) && !pane_is_working(&failed));
    }
}
