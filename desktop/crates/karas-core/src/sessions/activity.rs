use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::herdr::{HerdrPane, HerdrSnapshot};
use crate::system::config::{karas_config_dir, write_file_atomic};

/// Persisted UI preferences for pane organization and notification muting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPrefsState {
    pub pinned_panes: Vec<String>,
    pub muted_panes: HashSet<String>,
    /// The workspace the sidebar shows, or nothing if it shows all.
    pub workspace: String,
    /// The agent last started from the new session dialog, the computer it was started on, and the
    /// folder on each. This computer is the empty one.
    pub last_agent: String,
    pub last_place: String,
    pub last_folders: HashMap<String, String>,
    /// The notes on a picture are listed beside it.
    pub lists_notes: bool,
}

/// High-level notification emitted when a tracked pane transitions state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationEvent {
    NeedsAttention {
        pane_id: String,
        title: String,
        kind: String,
    },
    Finished {
        pane_id: String,
        title: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PaneActivityState {
    address: String,
    status: String,
    blocked: bool,
    turns: u64,
    /// The last turn someone looked at, if anyone keeps track of it.
    seen: Option<u64>,
}

/// Resolves the UI preferences state file (`~/.config/karas/ui-state.json`).
pub fn ui_state_path() -> PathBuf {
    karas_config_dir().join("ui-state.json")
}

/// Tracks pane pin/mute/workspace preferences, unread badges, and status transitions.
#[derive(Debug, Clone)]
pub struct ActivityTracker {
    path: PathBuf,
    prefs: UiPrefsState,
    initialized: bool,
    prior_states: HashMap<String, PaneActivityState>,
    unread: HashSet<String>,
    /// The turn a session was at when it was last looked at, while it stays in view. Marked unread
    /// there, it stays so until it is looked at again.
    looked: HashMap<String, u64>,
    /// What was noted as seen but the core doesn't tell yet, by pane id.
    noted: HashMap<String, u64>,
    /// The same, still to be told to the core, by address.
    to_note: HashMap<String, u64>,
}

impl ActivityTracker {
    pub fn load() -> Self {
        Self::load_from(ui_state_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let prefs = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<UiPrefsState>(&raw).ok())
            .unwrap_or_default();
        Self {
            path,
            prefs,
            initialized: false,
            prior_states: HashMap::new(),
            unread: HashSet::new(),
            looked: HashMap::new(),
            noted: HashMap::new(),
            to_note: HashMap::new(),
        }
    }

    pub fn save(&self) {
        let Ok(mut body) = serde_json::to_string_pretty(&self.prefs) else {
            return;
        };
        body.push('\n');
        let Some(file_name) = self.path.file_name().and_then(|n| n.to_str()) else {
            return;
        };
        let dir = match self.path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let _ = write_file_atomic(dir, file_name, body.as_bytes());
    }

    pub fn is_pinned(&self, pane_id: &str) -> bool {
        self.prefs.pinned_panes.iter().any(|id| id == pane_id)
    }

    pub fn toggle_pin(&mut self, pane_id: &str) {
        if let Some(pos) = self.prefs.pinned_panes.iter().position(|id| id == pane_id) {
            self.prefs.pinned_panes.remove(pos);
        } else {
            self.prefs.pinned_panes.push(pane_id.to_string());
        }
        self.save();
    }

    pub fn is_muted(&self, pane_id: &str) -> bool {
        self.prefs.muted_panes.contains(pane_id)
    }

    pub fn toggle_mute(&mut self, pane_id: &str) {
        if !self.prefs.muted_panes.remove(pane_id) {
            self.prefs.muted_panes.insert(pane_id.to_string());
        }
        self.save();
    }

    pub fn workspace(&self) -> Option<&str> {
        Some(self.prefs.workspace.as_str()).filter(|name| !name.is_empty())
    }

    pub fn set_workspace(&mut self, name: Option<String>) {
        self.prefs.workspace = name.unwrap_or_default();
        self.save();
    }

    pub fn last_agent(&self) -> &str {
        &self.prefs.last_agent
    }

    pub fn last_place(&self) -> &str {
        &self.prefs.last_place
    }

    pub fn last_folder(&self, place: &str) -> Option<&str> {
        self.prefs.last_folders.get(place).map(String::as_str)
    }

    pub fn note_start(&mut self, agent: &str, place: &str, folder: &str) {
        self.prefs.last_agent = agent.to_string();
        self.prefs.last_place = place.to_string();
        self.prefs.last_folders.insert(place.to_string(), folder.to_string());
        self.save();
    }

    pub fn lists_notes(&self) -> bool {
        self.prefs.lists_notes
    }

    pub fn set_lists_notes(&mut self, lists: bool) {
        self.prefs.lists_notes = lists;
        self.save();
    }

    pub fn is_unread(&self, pane_id: &str) -> bool {
        self.unread.contains(pane_id)
    }

    pub fn unread_count(&self) -> usize {
        self.unread.len()
    }

    pub fn mark_read(&mut self, pane_id: &str) {
        self.unread.remove(pane_id);
        if let Some(pane) = self.prior_states.get(pane_id)
            && pane.seen.is_none_or(|seen| seen < pane.turns)
        {
            self.note(pane_id, pane.turns);
        }
    }

    pub fn mark_unread(&mut self, pane_id: &str) {
        self.unread.insert(pane_id.to_string());
        // Before its first turn is over there is nothing the others could show as unread.
        if let Some(pane) = self.prior_states.get(pane_id)
            && pane.turns > 0
        {
            self.note(pane_id, pane.turns - 1);
        }
    }

    fn note(&mut self, pane_id: &str, turn: u64) {
        if let Some(pane) = self.prior_states.get_mut(pane_id) {
            pane.seen = Some(turn);
            self.noted.insert(pane_id.to_string(), turn);
            self.to_note.insert(pane.address.clone(), turn);
        }
    }

    /// What is to be told to the core as seen, by address.
    pub fn take_notes(&mut self) -> HashMap<String, u64> {
        std::mem::take(&mut self.to_note)
    }

    /// The core couldn't be told, so what it says counts again.
    pub fn forget_note(&mut self, address: &str) {
        self.noted.remove(&format!("hc:{address}"));
    }

    pub fn pinned_set(&self) -> HashSet<String> {
        self.prefs.pinned_panes.iter().cloned().collect()
    }

    pub fn muted_set(&self) -> &HashSet<String> {
        &self.prefs.muted_panes
    }

    pub fn unread_set(&self) -> &HashSet<String> {
        &self.unread
    }
    pub fn mark_all_read(&mut self) {
        for pane_id in self.unread.clone() {
            self.mark_read(&pane_id);
        }
    }

    /// Compares the sessions with how they were. `looking_at` is the one in front of the user.
    pub fn ingest_snapshot(
        &mut self,
        snapshot: &HerdrSnapshot,
        looking_at: Option<&str>,
    ) -> Vec<NotificationEvent> {
        let mut events = Vec::new();
        let first = !std::mem::replace(&mut self.initialized, true);
        let prior = std::mem::take(&mut self.prior_states);
        for pane in &snapshot.panes {
            // Nothing is news until it is known again, and then only what is new since.
            if pane.cut_off.is_some()
                && let Some(known) = prior.get(&pane.id)
            {
                self.prior_states.insert(pane.id.clone(), known.clone());
                continue;
            }
            let mut current = snapshot_state(pane);
            if self.noted.get(&pane.id) == pane.seen.as_ref() {
                self.noted.remove(&pane.id);
            }
            current.seen = self.noted.get(&pane.id).copied().or(pane.seen);
            let prev = prior.get(&pane.id);
            let was_blocked = prev.is_some_and(|s| s.blocked);
            let was_working = prev.is_some_and(|s| is_working(&s.status));
            let in_view = looking_at == Some(pane.id.as_str());
            let new_turn = prev.is_some_and(|s| s.turns < current.turns);
            let is_seen = current.seen.is_some_and(|seen| seen >= current.turns);

            let event = if first {
                None
            } else if !was_blocked && current.blocked {
                Some(NotificationEvent::NeedsAttention {
                    pane_id: pane.id.clone(),
                    title: pane_title(pane),
                    kind: blocked_kind_label(pane),
                })
            } else if new_turn && is_seen {
                // Someone watched it finish on another client.
                None
            } else if !current.blocked && was_working && is_settled(&current.status) {
                Some(NotificationEvent::Finished {
                    pane_id: pane.id.clone(),
                    title: pane_title(pane),
                })
            } else {
                None
            };
            let news = event.is_some();
            let finished = matches!(event, Some(NotificationEvent::Finished { .. }));
            let was_unread = self.unread.contains(&pane.id);
            let busy = !current.blocked && is_working(&current.status);
            let unread = news
                || match current.seen {
                    Some(_) if is_seen => current.blocked && was_unread,
                    Some(_) => !busy || was_unread,
                    None => was_unread,
                };
            if unread {
                self.unread.insert(pane.id.clone());
            } else {
                self.unread.remove(&pane.id);
            }
            let (turns, unnoted) = (current.turns, current.seen.is_none());
            self.prior_states.insert(pane.id.clone(), current);
            if in_view {
                // Once per turn, or a session marked unread would not stay so.
                let looked = self.looked.insert(pane.id.clone(), turns);
                if news || looked != Some(turns) {
                    self.mark_read(&pane.id);
                }
            } else if turns > 0 && (news && unnoted || finished && is_seen) {
                // Kept with the session, it is still unread when Karas is opened again.
                self.note(&pane.id, turns - 1);
            }
            events.extend(event.filter(|_| !in_view && !self.is_muted(&pane.id)));
        }

        self.unread.retain(|id| self.prior_states.contains_key(id));
        self.noted.retain(|id, _| self.prior_states.contains_key(id));
        self.looked.retain(|id, _| looking_at == Some(id.as_str()));
        events
    }
}

fn snapshot_state(pane: &HerdrPane) -> PaneActivityState {
    // What it left running wakes it, so it isn't done.
    let status = if pane.background > 0 { "working" } else { pane.status.as_str() };
    PaneActivityState {
        address: pane.address.clone(),
        status: status.to_string(),
        blocked: pane.needs_attention(),
        turns: pane.turns,
        seen: pane.seen,
    }
}

fn is_working(status: &str) -> bool {
    matches!(status, "working" | "running")
}

fn is_settled(status: &str) -> bool {
    matches!(status, "idle" | "done" | "")
}

fn blocked_kind_label(pane: &HerdrPane) -> String {
    let trimmed = pane.blocked_kind.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else if !pane.error.is_empty() {
        "error".to_string()
    } else if pane.status == "waiting" {
        "waiting".to_string()
    } else {
        "blocked".to_string()
    }
}

fn pane_title(pane: &HerdrPane) -> String {
    let title = pane.conversation_title();
    if !title.is_empty() {
        title
    } else {
        pane.id.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn make_pane(id: &str, title: &str, status: &str, blocked_kind: &str) -> HerdrPane {
        HerdrPane {
            id: id.to_string(),
            title: title.to_string(),
            status: status.to_string(),
            blocked_kind: blocked_kind.to_string(),
            ..HerdrPane::default()
        }
    }

    fn make_snapshot(panes: Vec<HerdrPane>) -> HerdrSnapshot {
        HerdrSnapshot {
            online: true,
            panes,
            ..HerdrSnapshot::default()
        }
    }

    fn temp_state_path(label: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("karas-activity-{label}-{}", Uuid::new_v4()))
            .join("ui-state.json")
    }

    #[test]
    fn initial_snapshot_is_silent() {
        let mut tracker = ActivityTracker::load_from(temp_state_path("initial"));
        let snap = make_snapshot(vec![
            make_pane("p1", "Build", "working", ""),
            make_pane("p2", "Review", "blocked", "permission"),
            make_pane("p3", "Idle", "done", ""),
        ]);

        let events = tracker.ingest_snapshot(&snap, Some("p1"));
        assert!(events.is_empty());
        assert_eq!(tracker.unread_count(), 0);
        assert!(!tracker.is_unread("p1"));
        assert!(!tracker.is_unread("p2"));
        assert!(!tracker.is_unread("p3"));
    }

    #[test]
    fn working_to_done_marks_unread_and_emits_finished() {
        let mut tracker = ActivityTracker::load_from(temp_state_path("finished"));
        let s1 = make_snapshot(vec![
            make_pane("p1", "Active", "idle", ""),
            make_pane("p2", "Refactor", "working", ""),
        ]);
        assert!(tracker.ingest_snapshot(&s1, Some("p1")).is_empty());

        let s2 = make_snapshot(vec![
            make_pane("p1", "Active", "idle", ""),
            make_pane("p2", "Refactor", "done", ""),
        ]);
        let events = tracker.ingest_snapshot(&s2, Some("p1"));
        assert_eq!(
            events,
            vec![NotificationEvent::Finished {
                pane_id: "p2".to_string(),
                title: "Refactor".to_string(),
            }]
        );
        assert!(tracker.is_unread("p2"));
        assert_eq!(tracker.unread_count(), 1);

        // Pruning removed pane clears its unread flag.
        let s3 = make_snapshot(vec![make_pane("p1", "Active", "idle", "")]);
        assert!(tracker.ingest_snapshot(&s3, Some("p1")).is_empty());
        assert!(!tracker.is_unread("p2"));
        assert_eq!(tracker.unread_count(), 0);
    }

    #[test]
    fn blocked_transition_marks_unread_and_emits_needs_attention() {
        let mut tracker = ActivityTracker::load_from(temp_state_path("blocked"));
        let s1 = make_snapshot(vec![
            make_pane("p1", "Active", "idle", ""),
            make_pane("p2", "Deploy", "working", ""),
        ]);
        assert!(tracker.ingest_snapshot(&s1, Some("p1")).is_empty());

        let s2 = make_snapshot(vec![
            make_pane("p1", "Active", "idle", ""),
            make_pane("p2", "Deploy", "blocked", "approval"),
        ]);
        let events = tracker.ingest_snapshot(&s2, Some("p1"));
        assert_eq!(
            events,
            vec![NotificationEvent::NeedsAttention {
                pane_id: "p2".to_string(),
                title: "Deploy".to_string(),
                kind: "approval".to_string(),
            }]
        );
        assert!(tracker.is_unread("p2"));

        // Staying blocked on subsequent snapshot does not re-notify.
        let events_again = tracker.ingest_snapshot(&s2, Some("p1"));
        assert!(events_again.is_empty());
    }

    #[test]
    fn muted_pane_suppresses_notifications_but_tracks_unread() {
        let path = temp_state_path("muted");
        let mut tracker = ActivityTracker::load_from(path.clone());
        tracker.toggle_mute("p2");

        let s1 = make_snapshot(vec![
            make_pane("p1", "Active", "idle", ""),
            make_pane("p2", "Noisy", "running", ""),
        ]);
        assert!(tracker.ingest_snapshot(&s1, Some("p1")).is_empty());

        let s2 = make_snapshot(vec![
            make_pane("p1", "Active", "idle", ""),
            make_pane("p2", "Noisy", "idle", ""),
        ]);
        let events = tracker.ingest_snapshot(&s2, Some("p1"));
        assert!(events.is_empty());
        assert!(tracker.is_unread("p2"));

        let s3 = make_snapshot(vec![
            make_pane("p1", "Active", "idle", ""),
            make_pane("p2", "Noisy", "waiting", ""),
        ]);
        let events2 = tracker.ingest_snapshot(&s3, Some("p1"));
        assert!(events2.is_empty());
        assert!(tracker.is_unread("p2"));

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn active_pane_is_auto_read() {
        let mut tracker = ActivityTracker::load_from(temp_state_path("active"));
        let s1 = make_snapshot(vec![
            make_pane("p1", "One", "working", ""),
            make_pane("p2", "Two", "working", ""),
        ]);
        assert!(tracker.ingest_snapshot(&s1, Some("p1")).is_empty());

        // p1 is active when it finishes -> not marked unread; p2 is inactive -> marked unread.
        let s2 = make_snapshot(vec![
            make_pane("p1", "One", "done", ""),
            make_pane("p2", "Two", "done", ""),
        ]);
        let _ = tracker.ingest_snapshot(&s2, Some("p1"));
        assert!(!tracker.is_unread("p1"));
        assert!(tracker.is_unread("p2"));
        assert_eq!(tracker.unread_count(), 1);

        // Switching active pane to p2 automatically clears its unread state.
        let _ = tracker.ingest_snapshot(&s2, Some("p2"));
        assert!(!tracker.is_unread("p2"));
        assert_eq!(tracker.unread_count(), 0);
    }

    #[test]
    fn what_is_unread_is_kept_with_the_session() {
        let mut tracker = ActivityTracker::load_from(temp_state_path("seen"));
        let pane = |turns: u64, seen: Option<u64>, status: &str| {
            let (id, address) = ("hc:t1".to_string(), "t1".to_string());
            HerdrPane { address, turns, seen, id, ..make_pane("", "One", status, "") }
        };
        let at = |tracker: &mut ActivityTracker, pane: HerdrPane, looking: bool| {
            let looking = looking.then_some("hc:t1");
            tracker.ingest_snapshot(&make_snapshot(vec![pane]), looking).len()
        };
        let noted = |tracker: &mut ActivityTracker| tracker.take_notes().get("t1").copied();

        // It finished while Karas was closed.
        assert_eq!(at(&mut tracker, pane(3, Some(2), "done"), false), 0);
        assert!(tracker.is_unread("hc:t1"));
        assert_eq!(noted(&mut tracker), None);
        at(&mut tracker, pane(3, Some(2), "done"), true);
        assert!(!tracker.is_unread("hc:t1"));
        assert_eq!(noted(&mut tracker), Some(3));
        // The core is still asked before it was told.
        at(&mut tracker, pane(3, Some(2), "done"), true);
        assert!(!tracker.is_unread("hc:t1"));
        at(&mut tracker, pane(3, Some(3), "done"), true);

        // Marked unread in view, it stays so until it is looked at again.
        tracker.mark_unread("hc:t1");
        assert_eq!(noted(&mut tracker), Some(2));
        at(&mut tracker, pane(3, Some(2), "done"), true);
        assert!(tracker.is_unread("hc:t1"));
        at(&mut tracker, pane(3, Some(2), "done"), false);
        at(&mut tracker, pane(3, Some(2), "done"), true);
        assert!(!tracker.is_unread("hc:t1"));
        assert_eq!(noted(&mut tracker), Some(3));

        // Read on another client.
        at(&mut tracker, pane(3, Some(3), "done"), false);
        at(&mut tracker, pane(4, Some(3), "done"), false);
        assert!(tracker.is_unread("hc:t1"));
        at(&mut tracker, pane(4, Some(4), "done"), false);
        assert!(!tracker.is_unread("hc:t1"));

        // Nobody kept track of it so far.
        at(&mut tracker, pane(4, None, "working"), false);
        assert_eq!(at(&mut tracker, pane(5, None, "done"), false), 1);
        assert_eq!(noted(&mut tracker), Some(4));

        // Watched to its end on another client.
        at(&mut tracker, pane(5, Some(4), "working"), false);
        assert_eq!(at(&mut tracker, pane(6, Some(6), "done"), false), 0);
        assert!(!tracker.is_unread("hc:t1"));
    }

    #[test]
    fn a_session_with_something_left_running_is_not_finished() {
        let mut tracker = ActivityTracker::load_from(temp_state_path("background"));
        let mut events = |status: &str, background: usize| {
            let pane = HerdrPane { background, ..make_pane("p1", "One", status, "") };
            tracker.ingest_snapshot(&make_snapshot(vec![pane]), None).len()
        };
        assert_eq!(events("working", 0), 0);
        assert_eq!(events("done", 1), 0);
        assert_eq!(events("working", 0), 0);
        assert_eq!(events("done", 0), 1);
    }

    #[test]
    fn pin_mute_and_workspace_persist_roundtrip() {
        let path = temp_state_path("roundtrip");
        {
            let mut tracker = ActivityTracker::load_from(path.clone());
            assert!(!tracker.is_pinned("p1"));
            assert!(!tracker.is_muted("p2"));
            assert_eq!(tracker.workspace(), None);

            tracker.toggle_pin("p1");
            tracker.toggle_pin("p3");
            tracker.toggle_mute("p2");
            tracker.set_workspace(Some("shop".into()));
        }

        let mut reloaded = ActivityTracker::load_from(path.clone());
        assert!(reloaded.is_pinned("p1"));
        assert!(reloaded.is_pinned("p3"));
        assert!(!reloaded.is_pinned("p2"));
        assert!(reloaded.is_muted("p2"));
        assert!(!reloaded.is_muted("p1"));
        assert_eq!(reloaded.workspace(), Some("shop"));

        // Toggle off and verify persistence again.
        reloaded.toggle_pin("p1");
        reloaded.toggle_mute("p2");
        reloaded.set_workspace(None);

        let reloaded_again = ActivityTracker::load_from(path.clone());
        assert!(!reloaded_again.is_pinned("p1"));
        assert!(reloaded_again.is_pinned("p3"));
        assert!(!reloaded_again.is_muted("p2"));
        assert_eq!(reloaded_again.workspace(), None);

        // From when chats could be grouped by their workspace.
        fs::write(&path, r#"{ "pinnedPanes": ["p1"], "groupByWorkspace": true }"#).unwrap();
        assert!(ActivityTracker::load_from(path.clone()).is_pinned("p1"));

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
