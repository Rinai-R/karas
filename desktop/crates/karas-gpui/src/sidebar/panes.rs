//! What sessions are up to, whose they are, and their order.

use std::collections::HashSet;

use chrono::TimeZone;
use karas_core::bots::workspace::BotPartition;
use karas_core::herdr::{HerdrPane, HerdrSnapshot};
use karas_core::system::i18n::{Lang, tr};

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

/// Deterministic priority ordering matching sidebar visual order (`Cmd+1..9`):
/// 1. `Needs you` (blocked / waiting), newest first.
/// 2. `Working`, newest first.
/// 3. `Settled` (remaining unassigned live panes), newest first.
///
/// Only those in the workspace `selected`, if one is.
pub fn ordered_quick_jump_panes<'a>(
    snapshot: &'a HerdrSnapshot,
    partition: &BotPartition,
    selected: Option<&str>,
) -> Vec<&'a HerdrPane> {
    let panes: Vec<&HerdrPane> =
        snapshot.panes.iter().filter(|p| is_in_view(p, selected, partition)).collect();
    let mut needs: Vec<&HerdrPane> =
        panes.iter().copied().filter(|p| pane_needs_attention(p)).collect();
    needs.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));

    let mut seen: HashSet<&str> = needs.iter().map(|p| p.id.as_str()).collect();
    let mut working: Vec<&HerdrPane> = panes
        .iter()
        .copied()
        .filter(|p| {
            !partition.owned_panes.contains(&p.id)
                && pane_is_working(p)
                && seen.insert(p.id.as_str())
        })
        .collect();
    working.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));

    let mut settled: Vec<&HerdrPane> = panes
        .into_iter()
        .filter(|p| !partition.owned_panes.contains(&p.id) && seen.insert(p.id.as_str()))
        .collect();
    settled.sort_by(|a, b| b.last_active_ms.cmp(&a.last_active_ms));

    needs.extend(working);
    needs.extend(settled);
    needs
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
