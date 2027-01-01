//! Which workspace the sidebar shows, and what is in it.

use gpui::Context;
use karas_core::topic::Topic;
use karas_core::workspace::KarasProfileSession;

use super::KarasApp;
use crate::sidebar::{is_in_view, is_main_session, pane_needs_attention, workspace_label_for_pane};

/// A workspace as the sidebar offers it.
pub struct WorkspaceTab {
    pub name: String,
    /// A session in it waits for the user.
    pub waits: bool,
}

impl KarasApp {
    /// The workspaces there are: the user's own, and those that sessions and topics are in.
    pub(super) fn workspace_tabs(&self) -> Vec<WorkspaceTab> {
        let mut tabs: Vec<WorkspaceTab> = Vec::new();
        let mut add = |name: String, waits: bool| match tabs.iter_mut().find(|tab| tab.name == name) {
            _ if name.is_empty() => {}
            Some(tab) => tab.waits |= waits,
            None => tabs.push(WorkspaceTab { name, waits }),
        };
        for own in &self.workspace.workspaces {
            add(own.name.clone(), false);
        }
        for pane in &self.sessions.snapshot().panes {
            if !is_main_session(pane, &self.partition) {
                add(workspace_label_for_pane(pane), pane_needs_attention(pane));
            }
        }
        for topic in self.topics.list.iter().filter(|topic| !topic.archived) {
            add(self.workspace_of_topic(topic), false);
        }
        tabs
    }

    /// The picked workspace. `None` shows all, also if it isn't there or is the only one.
    pub(super) fn selected_workspace(&self) -> Option<&str> {
        let name = self.activity.workspace()?;
        let tabs = self.workspace_tabs();
        (tabs.len() > 1 && tabs.iter().any(|tab| tab.name == name)).then_some(name)
    }

    /// The user picked one in the sidebar. A search goes through all, so that ends.
    pub(super) fn pick_workspace(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        if self.search_open && !self.search_input.read(cx).text().trim().is_empty() {
            self.toggle_search(cx);
        }
        self.select_workspace(name, cx);
    }

    fn select_workspace(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        self.activity.set_workspace(name);
        cx.notify();
    }

    /// One that went doesn't come back by itself later.
    pub(super) fn forget_gone_workspace(&mut self) {
        // Until both are read, nothing tells that it is gone.
        let is_known = self.sessions.snapshot().online && self.topics.loaded;
        if is_known && self.activity.workspace().is_some() && self.selected_workspace().is_none() {
            self.activity.set_workspace(None);
        }
    }

    /// Goes along to the workspace of what was just opened, unless all are shown.
    fn follow_to_workspace(&mut self, name: String, cx: &mut Context<Self>) {
        if !name.is_empty() && self.selected_workspace().is_some_and(|now| now != name) {
            self.select_workspace(Some(name), cx);
        }
    }

    pub(super) fn follow_session_to_workspace(&mut self, id: &str, cx: &mut Context<Self>) {
        let archived = self.archive.open.as_ref().filter(|pane| pane.id == id);
        let name = match self.sessions.snapshot().panes.iter().find(|pane| pane.id == id) {
            Some(pane) if is_main_session(pane, &self.partition) => return,
            Some(pane) => workspace_label_for_pane(pane),
            None => {
                let Some(pane) = archived else { return };
                self.sessions.workspace_of(&pane.workspace_tag, &pane.cwd)
            }
        };
        self.follow_to_workspace(name, cx);
    }

    pub(super) fn follow_topic_to_workspace(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(topic) = self.topics.list.iter().find(|topic| topic.id == id) else { return };
        self.follow_to_workspace(self.workspace_of_topic(topic), cx);
    }

    fn workspace_of_topic(&self, topic: &Topic) -> String {
        self.sessions.workspace_of("", &topic.folder)
    }

    /// The topics in the workspace `picked`, or all.
    pub(super) fn topics_in(&self, picked: Option<&str>) -> Vec<&Topic> {
        let is_there = |topic: &&Topic| picked.is_none_or(|name| self.workspace_of_topic(topic) == name);
        self.topics.list.iter().filter(is_there).collect()
    }

    /// What is archived of a bot's in the workspace `picked`, or all. What was at work last is first.
    pub(super) fn archived_in(&self, picked: Option<&str>, bot: &str) -> Vec<&KarasProfileSession> {
        let is_there = |session: &&KarasProfileSession| {
            let folder = session.kept().map_or("", |kept| &kept.folder);
            picked.is_none_or(|name| self.sessions.workspace_of(&session.workspace, folder) == name)
        };
        let all = self.workspace.archived_of(bot, &self.sessions.snapshot().panes);
        all.into_iter().filter(is_there).collect()
    }

    /// The first session the sidebar shows, or else the first there is.
    pub(super) fn first_session(&self) -> Option<String> {
        let panes = &self.sessions.snapshot().panes;
        let picked = self.selected_workspace();
        let shown = panes.iter().find(|pane| is_in_view(pane, picked, &self.partition));
        shown.or(panes.first()).map(|pane| pane.id.clone())
    }

    /// Where new sessions start while a workspace is picked, if it has a folder.
    pub(super) fn workspace_folder(&self) -> Option<String> {
        let name = self.selected_workspace()?;
        let known = self.sessions.snapshot().workspaces.iter().find(|w| w.label == name);
        let of_topic = || self.topics_in(Some(name)).first().map(|topic| &topic.folder);
        known.map(|w| &w.folder).or_else(of_topic).filter(|folder| !folder.is_empty()).cloned()
    }

    /// What a session started now is labelled with. One of the user's own workspaces may have no
    /// folder, and only holds what is put in it.
    pub(super) fn workspace_label(&self) -> String {
        let own = |name: &&str| self.workspace.workspaces.iter().any(|w| w.name == **name);
        self.selected_workspace().filter(own).unwrap_or_default().to_string()
    }
}
