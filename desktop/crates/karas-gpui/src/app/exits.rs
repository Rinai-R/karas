//! What was closed a moment ago and is still seen going. The rest of the app takes it for closed:
//! only drawing asks here.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{Context, Entity, ScrollHandle};
use karas_core::bots::topic::Member;
use karas_core::sessions::prompt::PendingPrompt;
use karas_core::transcript::{ChatItemKind, SentBy};

use super::telling::Place;
use super::text_menu::TextMenu;
use super::{ActiveModal, KarasApp};
use crate::chat::chat_view::is_away_from_end;
use crate::chat::header::ActiveSurface;
use crate::chat::model_picker::{active_effort, active_model};
use crate::command::Def;
use crate::app::launch::Choice;
use crate::content::chat_selection::{SelectionEnd, Surface, selection_end};
use crate::inspector::files_panel::is_code_selected;
use crate::picture::PictureViewer;
use crate::settings::trigger_list::Row;
use crate::sidebar::PaneMenu;
use crate::sidebar::workspace_bar::Opener;
use crate::ui::motion::{Exit, FOLD, LEAVE, REVEAL_CLOSE};
use crate::ui::notice_bar::Notice;

#[derive(Default)]
pub struct Exits {
    pub search: Exit,
    pub pane_menu: Exit<PaneMenu>,
    /// The picked workspace in the header, and the menu of all.
    pub space_name: Exit,
    pub space_menu: Exit<Opener>,
    /// With the row that is marked.
    pub scope_menu: Exit<Option<usize>>,
    /// The rows of all bots, and those below each.
    pub bots: Exit,
    pub bot_rows: HashMap<String, Exit>,
    pub config_error: Exit<String>,
    /// What is said over everything else.
    pub over: Exit<Notice>,
    pub viewer: Exit<Entity<PictureViewer>>,
    /// The open dialog and those on their way out.
    pub(super) modals: Vec<(ActiveModal, Exit)>,
    /// What the editor of a bot says of its triggers. It may be deleted there.
    pub bot_triggers: Exit<Vec<Row>>,
    pub versions: Exit,
    /// In the new session dialog: the folders, all there is to fill in, and what a computer that can't
    /// be used says in its place.
    pub new_folders: Exit,
    pub new_form: Exit,
    pub new_blocked: Exit<Choice>,
    /// On the page of remote control: what each device may do, and the fields for the relay.
    pub devices: HashMap<String, Exit>,
    pub relay: Exit,
    pub here: Here,
}

/// What belongs to the conversation, terminal or topic that is shown. Another one is there at once,
/// without what goes in the last.
#[derive(Default)]
pub struct Here {
    pane: Option<String>,
    bot: Option<String>,
    topic: Option<String>,
    surface: Option<ActiveSurface>,

    /// What is said above the composer, or in the header.
    pub banner: Exit<Notice>,
    /// How many were removed from the composer.
    pub removed_notes: Exit<usize>,
    /// With the model and the effort that are marked.
    pub models: Exit<String>,
    pub efforts: Exit<String>,
    /// What fits what is typed, and which is picked.
    pub commands: Exit<(Vec<&'static Def>, usize)>,
    pub files: Exit<(Vec<String>, usize)>,
    pub members: Exit<(Vec<Member>, usize)>,
    pub prompt: Exit<PendingPrompt>,
    pub find: Exit,
    /// The messages from other sessions that are unfolded because of what is searched for.
    pub found: HashMap<String, Exit>,
    pub jump: Exit,
    /// What the bars beside a selection belong to.
    pub selection: Exit<Rc<SelectionEnd>>,
    pub side_selection: Exit<Rc<SelectionEnd>>,
    pub terminal_selection: Exit,
    /// Only of code that can be commented on.
    pub change_selection: Exit<Rc<SelectionEnd>>,
    pub text_menu: Exit<Rc<TextMenu>>,
    pub side: Exit,
    pub topic_panel: Exit,
}

/// Keeps an exit for each that is in `now`, or was a moment ago.
fn follow_each(
    exits: &mut HashMap<String, Exit>,
    now: &HashSet<String>,
    stay: Duration,
    cx: &Context<KarasApp>,
) {
    for id in now {
        if !exits.contains_key(id) {
            exits.insert(id.clone(), Exit::default());
        }
    }
    exits.retain(|id, exit| {
        exit.follow(now.contains(id).then_some(()), stay, cx);
        exit.shown().is_some()
    });
}

impl KarasApp {
    /// Notices what the last frame showed and this one doesn't.
    pub(super) fn track_exits(&mut self, cx: &Context<Self>) {
        let mut exits = std::mem::take(&mut self.exits);
        exits.search.follow(self.search_open.then_some(()), FOLD, cx);
        exits.pane_menu.follow(self.pane_menu(), LEAVE, cx);
        self.settle_space_menu();
        let is_past = self.spaces.places.is_past.get();
        exits.space_name.follow(is_past.then_some(()), LEAVE, cx);
        exits.space_menu.follow(self.spaces.open, LEAVE, cx);
        self.settle_scope_menu();
        exits.scope_menu.follow(self.scopes.menu, LEAVE, cx);
        exits.bots.follow((!self.bots_collapsed).then_some(()), LEAVE, cx);
        follow_each(&mut exits.bot_rows, &self.expanded_bots, LEAVE, cx);
        exits.config_error.follow(self.external_cfg_error.clone(), LEAVE, cx);
        exits.viewer.follow(self.viewer.clone(), LEAVE, cx);
        let open = self.active_modal;
        if open != ActiveModal::None && exits.modals.iter().all(|(modal, _)| *modal != open) {
            exits.modals.push((open, Exit::default()));
        }
        exits.modals.retain_mut(|(modal, exit)| {
            exit.follow((*modal == open).then_some(()), LEAVE, cx);
            exit.shown().is_some()
        });
        let triggers = (open == ActiveModal::BotEditor).then(|| self.bot_triggers());
        exits.bot_triggers.follow(triggers, LEAVE, cx);
        exits.versions.follow(self.settings_versions_open.then_some(()), FOLD, cx);
        if self.active_modal == ActiveModal::NewChat {
            let blocked = self.new_session_choice().filter(|choice| !choice.is_ready);
            exits.new_form.follow(blocked.is_none().then_some(()), FOLD, cx);
            exits.new_blocked.follow(blocked, FOLD, cx);
            exits.new_folders.follow(self.new_session.folders_open.then_some(()), FOLD, cx);
        } else if exits.modals.iter().all(|(modal, _)| *modal != ActiveModal::NewChat) {
            exits.new_form.forget();
            exits.new_blocked.forget();
            exits.new_folders.forget();
        }
        follow_each(&mut exits.devices, &self.remote.opened.iter().cloned().collect(), FOLD, cx);
        exits.relay.follow(self.remote.relay_open.then_some(()), FOLD, cx);

        let notice = self.notice();
        let said = |over: bool| {
            notice.as_ref().filter(|(_, place)| (*place == Place::Over) == over).map(|(said, _)| said.clone())
        };
        exits.over.follow(said(true), LEAVE, cx);

        let here = &mut exits.here;
        let surface = Some(self.shown_surface());
        if here.pane != self.active_pane_id
            || here.bot != self.active_bot_id
            || here.topic != self.topics.open
            || here.surface != surface
        {
            *here = Here {
                pane: self.active_pane_id.clone(),
                bot: self.active_bot_id.clone(),
                topic: self.topics.open.clone(),
                surface,
                ..Default::default()
            };
            self.text_menu = None;
        }
        here.text_menu.follow(self.text_menu.clone(), LEAVE, cx);
        here.banner.follow(said(false), FOLD, cx);
        here.removed_notes.follow(self.notes.removed_here(), FOLD, cx);
        if !self.notes.is_empty() && self.notes.removed_here().is_none() {
            // They are back, at the same place.
            here.removed_notes.forget();
        }
        let launch = (self.model_menu_open || self.effort_menu_open).then(|| self.active_launch());
        let transcript = &self.feed.snapshot;
        let marked = |open: bool, mark: fn(&_, &_) -> String| {
            launch.as_ref().filter(|_| open).map(|launch| mark(transcript, launch))
        };
        let model = marked(self.model_menu_open, |t, l| active_model(t, l).to_string());
        let effort = marked(self.effort_menu_open, |t, l| active_effort(t, l).to_string());
        here.models.follow(model, LEAVE, cx);
        here.efforts.follow(effort, LEAVE, cx);
        here.members.follow(self.offered_members(cx), LEAVE, cx);
        here.prompt.follow(self.asked().map(|asked| asked.prompt.clone()), FOLD, cx);
        here.find.follow(self.chat_find_open.then_some(()), LEAVE, cx);
        follow_each(&mut here.found, &self.found_letters(cx), REVEAL_CLOSE, cx);
        let away = !transcript.items.is_empty()
            && !self.chat_pinned_bottom
            && is_away_from_end(&self.chat_scroll_handle);
        here.jump.follow(away.then_some(()), LEAVE, cx);
        // The bars make way for the menu, and come back when it goes.
        let has_menu = self.text_menu.is_some();
        let end = |surface, scroll: &ScrollHandle| {
            selection_end(surface, scroll.bounds()).filter(|_| !has_menu).map(Rc::new)
        };
        let selected = end(Surface::Main, &self.chat_scroll_handle);
        if selected.is_some() {
            // Kept while the bar goes, which then has nothing selected.
            self.notes.can_note = self.selected_passage().is_some();
        }
        here.selection.follow(selected, LEAVE, cx);
        here.side_selection.follow(end(Surface::Side, &self.side_scroll), LEAVE, cx);
        let picked = !has_menu && self.has_picked_in_terminal(cx);
        here.terminal_selection.follow(picked.then_some(()), LEAVE, cx);
        let change = end(Surface::Changes, &self.reviews.scroll);
        let change = change.filter(|_| self.can_review() && is_code_selected());
        here.change_selection.follow(change, LEAVE, cx);
        here.side.follow(self.side_open.then_some(()), REVEAL_CLOSE, cx);
        here.topic_panel.follow(self.is_topic_panel_open().then_some(()), REVEAL_CLOSE, cx);
        self.exits = exits;
    }

    /// The messages from other sessions that have what is searched for.
    fn found_letters(&self, cx: &Context<Self>) -> HashSet<String> {
        let needle = match self.chat_find_open {
            true => self.chat_find_input.read(cx).text().trim().to_lowercase(),
            false => String::new(),
        };
        if needle.is_empty() {
            return HashSet::new();
        }
        let has_it = |kind: &ChatItemKind| match kind {
            ChatItemKind::User { text, sender: Some(SentBy::Session { .. }), .. } => {
                text.to_lowercase().contains(&needle)
            }
            _ => false,
        };
        let items = self.feed.snapshot.items.iter();
        items.filter(|item| has_it(&item.kind)).map(|item| item.id.clone()).collect()
    }

    fn pane_menu(&self) -> Option<PaneMenu> {
        let (id, x, y) = self.sidebar_context_menu.as_ref()?;
        let pane = self.sessions.snapshot().panes.iter().find(|p| p.id == *id)?;
        let mut workers = self.partition.worker_panes_by_bot.iter();
        Some(PaneMenu {
            at: (*x, *y),
            pinned: self.activity.pinned_set().contains(id),
            muted: self.activity.muted_set().contains(id),
            unread: self.activity.unread_set().contains(id),
            owned: self.partition.owned_panes.contains(id),
            owner: workers.find(|(_, panes)| panes.contains(id)).map(|(bot, _)| bot.clone()),
            pane: pane.clone(),
        })
    }
}
