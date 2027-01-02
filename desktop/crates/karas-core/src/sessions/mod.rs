//! The sessions as Karas shows them: what herdr-core tells, and on top of that what was just done
//! here and the core hasn't told yet.
//!
//! The core tells everything in order, so what is done here needs no deadline. It is shown until
//! the core tells of the same thing, and from then on the core's word counts.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::bots::workspace::{KarasWorkspace, arrange_workspaces, workspace_at};
use crate::herdr::{HerdrPane, HerdrSnapshot, derive_workspace_label};

pub mod activity;
pub mod archive;
pub mod arrivals;
pub mod asks;
pub mod message;
pub(crate) mod open_session;
pub mod outbox;
pub mod prompt;
pub mod sender;

/// What can be changed about a session from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The workspace it was put in.
    Workspace,
    /// The terminal it is a side chat of.
    SideOf,
    /// What the user calls it.
    Name,
}

impl Field {
    fn of(self, pane: &mut HerdrPane) -> &mut String {
        match self {
            Self::Workspace => &mut pane.workspace_tag,
            Self::SideOf => &mut pane.side_of,
            Self::Name => &mut pane.named,
        }
    }
}

/// A change made here. It counts for as long as the core tells what was there before.
#[derive(Debug)]
struct Edit {
    address: String,
    field: Field,
    was: String,
    now: String,
}

#[derive(Debug, Default)]
pub struct Sessions {
    /// As the core last told it.
    told: HerdrSnapshot,
    workspaces: Vec<KarasWorkspace>,
    /// Those of other computers, as the Karas there last told them.
    far: Vec<HerdrPane>,
    /// Started here, and not told by the core yet.
    started: Vec<HerdrPane>,
    /// Told to end here, but still listed by the core.
    ending: HashSet<String>,
    edits: Vec<Edit>,
    /// Those whose program ended by itself, until they are closed.
    ended: Vec<HerdrPane>,

    /// All of the above together, without the side chats.
    shown: HerdrSnapshot,
    side_chats: Vec<HerdrPane>,
    working_since: HashMap<String, Instant>,
}

impl Sessions {
    pub fn new(told: HerdrSnapshot, workspaces: &[KarasWorkspace]) -> Self {
        let mut this = Self { told, workspaces: workspaces.to_vec(), ..Default::default() };
        this.settle();
        this
    }

    /// What there is to show. Side chats are not in it.
    pub fn snapshot(&self) -> &HerdrSnapshot {
        &self.shown
    }

    /// The workspace of what has no terminal: the one it was put in by `tag`, or else the one a
    /// session in `folder` is in. Empty if there is neither.
    pub fn workspace_of(&self, tag: &str, folder: &str) -> String {
        if !tag.is_empty() || folder.is_empty() {
            return tag.to_string();
        }
        if let Some(own) = workspace_at(&self.workspaces, folder) {
            return own.name.clone();
        }
        let is_there = |pane: &&HerdrPane| pane.workspace_tag.is_empty() && pane.local_folder() == Some(folder);
        match self.shown.panes.iter().find(is_there) {
            Some(pane) => pane.workspace_label.clone(),
            None => derive_workspace_label("", folder, dirs::home_dir().as_deref()),
        }
    }

    /// The side chat last opened beside the session at `main`.
    pub fn side_chat(&self, main: &str) -> Option<&HerdrPane> {
        self.side_chats.iter().rev().find(|p| p.side_of == main)
    }

    pub fn is_side_chat(&self, address: &str) -> bool {
        self.side_chats.iter().any(|p| p.address == address)
    }

    pub fn working_since(&self, id: &str) -> Option<Instant> {
        self.working_since.get(id).copied()
    }

    /// The core's word, and those it no longer lists because they `ended` by themselves.
    pub fn take(&mut self, told: HerdrSnapshot, ended: Vec<HerdrPane>) {
        self.told = told;
        for pane in ended {
            if !self.is_ended(&pane.id) {
                self.ended.push(pane);
            }
        }
        self.settle();
    }

    /// The sessions of other computers that are worked with through the Karas there.
    pub fn take_far(&mut self, far: Vec<HerdrPane>) {
        if self.far != far {
            self.far = far;
            self.settle();
        }
    }

    /// The core is gone. Its sessions stay in view.
    pub fn lost(&mut self) {
        self.told.online = false;
        self.settle();
    }

    /// Another core may answer now, which won't tell what became of things done with the last.
    pub fn connected(&mut self) {
        self.started.clear();
        self.ending.clear();
        self.edits.clear();
    }

    pub fn arrange(&mut self, workspaces: &[KarasWorkspace]) {
        self.workspaces = workspaces.to_vec();
        self.settle();
    }

    pub fn started(&mut self, pane: HerdrPane) {
        self.started.push(pane);
        self.settle();
    }

    pub fn ending(&mut self, address: &str) {
        self.ending.insert(address.to_string());
        self.settle();
    }

    /// It couldn't be ended after all.
    pub fn goes_on(&mut self, address: &str) {
        self.ending.remove(address);
        self.settle();
    }

    pub fn change(&mut self, address: &str, field: Field, now: &str) {
        self.edits.retain(|e| e.address != address || e.field != field);
        let mut all = self.told.panes.iter_mut().chain(&mut self.far).chain(&mut self.started);
        if let Some(pane) = all.find(|p| p.address == address) {
            let was = field.of(pane).clone();
            let (address, now) = (address.to_string(), now.to_string());
            self.edits.push(Edit { address, field, was, now });
        }
        self.settle();
    }

    /// The change didn't get to the core.
    pub fn undo(&mut self, address: &str, field: Field) {
        self.edits.retain(|e| e.address != address || e.field != field);
        self.settle();
    }

    pub fn is_ended(&self, id: &str) -> bool {
        self.ended.iter().any(|p| p.id == id)
    }

    pub fn close_ended(&mut self, id: &str) {
        self.ended.retain(|p| p.id != id);
        self.settle();
    }

    /// Notes that someone looked at an ended session, about which the core has nothing more to
    /// say. False if it isn't one.
    pub fn see_ended(&mut self, address: &str, turn: u64) -> bool {
        let mut seen = false;
        for pane in self.ended.iter_mut().chain(&mut self.shown.panes) {
            if pane.ended.is_some() && pane.address == address {
                pane.seen = Some(turn);
                seen = true;
            }
        }
        seen
    }

    /// Lets go of what the core has told by now, and puts together what is shown.
    fn settle(&mut self) {
        let told = &mut self.told;
        self.started.retain(|p| !told.known.contains(&p.address));
        let (started, far) = (&mut self.started, &mut self.far);
        started.retain(|p| !far.iter().any(|f| f.address == p.address));
        self.ending
            .retain(|a| told.panes.iter().chain(&*far).chain(&*started).any(|p| p.address == *a));
        self.edits.retain(|edit| {
            let mut all = told.panes.iter_mut().chain(&mut *far).chain(&mut *started);
            all.find(|p| p.address == edit.address)
                .is_some_and(|pane| *edit.field.of(pane) == edit.was)
        });

        let mut shown = self.told.clone();
        shown.panes.extend(self.far.iter().chain(&self.started).cloned());
        shown.panes.retain(|p| !self.ending.contains(&p.address));
        for edit in &self.edits {
            if let Some(pane) = shown.panes.iter_mut().find(|p| p.address == edit.address) {
                edit.field.of(pane).clone_from(&edit.now);
            }
        }

        // A side chat whose main session is gone stays among the others, or it would run on with
        // no way to reach it.
        let mains: HashSet<String> =
            shown.panes.iter().filter(|p| p.side_of.is_empty()).map(|p| p.address.clone()).collect();
        (self.side_chats, shown.panes) =
            shown.panes.into_iter().partition(|p| mains.contains(&p.side_of));

        self.ended.retain(|ended| !shown.panes.iter().any(|p| p.id == ended.id));
        shown.panes.extend(self.ended.iter().cloned());
        arrange_workspaces(&mut shown, &self.workspaces);

        let working = |id: &String| shown.panes.iter().any(|p| p.id == *id && p.is_working());
        self.working_since.retain(|id, _| working(id));
        for pane in shown.panes.iter().filter(|p| p.is_working()) {
            self.working_since.entry(pane.id.clone()).or_insert_with(Instant::now);
        }
        self.shown = shown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(address: &str) -> HerdrPane {
        HerdrPane {
            id: format!("hc:{address}"),
            address: address.to_string(),
            agent: "omp".to_string(),
            ..Default::default()
        }
    }

    /// What the core tells: these live sessions, and the addresses of those that are over.
    fn told(panes: &[HerdrPane], over: &[&str]) -> HerdrSnapshot {
        let live = panes.iter().map(|p| p.address.clone());
        HerdrSnapshot {
            online: true,
            panes: panes.to_vec(),
            known: live.chain(over.iter().map(|a| a.to_string())).collect(),
            ..Default::default()
        }
    }

    fn shown(sessions: &Sessions) -> Vec<&str> {
        sessions.snapshot().panes.iter().map(|p| p.address.as_str()).collect()
    }

    #[test]
    fn a_started_session_stays_until_the_core_tells_of_it() {
        let mut sessions = Sessions::new(told(&[pane("t1")], &[]), &[]);
        sessions.started(pane("t2"));
        // The core was asked before it started.
        sessions.take(told(&[pane("t1")], &[]), Vec::new());
        assert_eq!(shown(&sessions), ["t1", "t2"]);
        sessions.take(told(&[pane("t1"), pane("t2")], &[]), Vec::new());
        assert_eq!(shown(&sessions), ["t1", "t2"]);
        sessions.take(told(&[pane("t1")], &["t2"]), Vec::new());
        assert_eq!(shown(&sessions), ["t1"]);

        // Over before the core told of it even once.
        sessions.started(pane("t3"));
        sessions.take(told(&[pane("t1")], &["t2", "t3"]), Vec::new());
        assert_eq!(shown(&sessions), ["t1"]);
    }

    #[test]
    fn a_change_counts_until_the_core_tells_something_new() {
        let labelled = |tag: &str| HerdrPane { workspace_tag: tag.to_string(), ..pane("t1") };
        let mut sessions = Sessions::new(told(&[labelled("old")], &[]), &[]);
        let label = |s: &Sessions| s.snapshot().panes[0].workspace_label.clone();
        sessions.change("t1", Field::Workspace, "mine");
        sessions.take(told(&[labelled("old")], &[]), Vec::new());
        assert_eq!(label(&sessions), "mine");
        // Someone else put it elsewhere after that.
        sessions.take(told(&[labelled("theirs")], &[]), Vec::new());
        assert_eq!(label(&sessions), "theirs");
        sessions.take(told(&[labelled("old")], &[]), Vec::new());
        assert_eq!(label(&sessions), "old");

        sessions.change("t1", Field::Workspace, "mine");
        sessions.undo("t1", Field::Workspace);
        assert_eq!(label(&sessions), "old");
    }

    #[test]
    fn side_chats_are_kept_apart_from_the_others() {
        let side = HerdrPane { side_of: "t1".to_string(), ..pane("t2") };
        let both = || told(&[pane("t1"), side.clone()], &[]);
        let mut sessions = Sessions::new(both(), &[]);
        assert_eq!(shown(&sessions), ["t1"]);
        assert_eq!(sessions.side_chat("t1").unwrap().address, "t2");

        sessions.ending("t2");
        sessions.take(both(), Vec::new());
        assert!(!sessions.is_side_chat("t2") && shown(&sessions) == ["t1"]);
        sessions.goes_on("t2");
        assert!(sessions.is_side_chat("t2"));

        sessions.change("t2", Field::SideOf, "");
        sessions.take(both(), Vec::new());
        assert_eq!(shown(&sessions), ["t1", "t2"]);

        // Its main session is gone.
        sessions.take(told(std::slice::from_ref(&side), &["t1"]), Vec::new());
        assert_eq!(shown(&sessions), ["t2"]);
    }

    #[test]
    fn a_session_that_ended_by_itself_stays_until_it_is_closed() {
        let mut sessions = Sessions::new(told(&[pane("t1"), pane("t2")], &[]), &[]);
        let ended = HerdrPane { ended: Some(Default::default()), ..pane("t2") };
        sessions.take(told(&[pane("t1")], &["t2"]), vec![ended]);
        sessions.take(told(&[pane("t1")], &["t2"]), Vec::new());
        assert_eq!(shown(&sessions), ["t1", "t2"]);
        assert!(sessions.see_ended("t2", 4) && !sessions.see_ended("t1", 4));
        assert_eq!(sessions.snapshot().panes[1].seen, Some(4));
        sessions.close_ended("hc:t2");
        assert_eq!(shown(&sessions), ["t1"]);
    }
}
