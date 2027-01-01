//! Since when the panel shows changes: this turn, the last commit, or the whole session.

use gpui::{Context, Window};
use karas_core::review::starts::Scope;
use karas_core::system::i18n::Lang;

use super::{ActiveModal, KarasApp};
use crate::content::chat_selection::clear_change_selection;
use crate::inspector::files_panel::{InspectorTab, ScopeAct, scope_name, scopes_of};

#[derive(Default)]
pub(super) struct Scopes {
    /// The row of the open menu that Enter takes.
    pub(super) menu: Option<Option<usize>>,
    /// It took the keyboard, which goes back once it is closed.
    pub(super) has_keys: bool,
    /// What was picked, until its changes are read.
    pub(super) picked: Option<Scope>,
}

impl KarasApp {
    pub(super) fn act_on_scope(&mut self, act: ScopeAct, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        match act {
            ScopeAct::Menu => {
                if self.scopes.menu.take().is_some() {
                    return;
                }
                self.model_menu_open = false;
                self.effort_menu_open = false;
                self.sidebar_context_menu = None;
                self.spaces.open = None;
                let now = self.shown_scope();
                self.scopes.menu = Some(scopes_of(&self.inspector_snap).iter().position(|scope| *scope == now));
                self.scopes.has_keys = true;
                // Its keys would else go to the composer or the terminal.
                window.focus(&self.focus_handle, cx);
            }
            ScopeAct::Point(row) => {
                if let Some(marked) = &mut self.scopes.menu {
                    *marked = Some(row);
                }
            }
            ScopeAct::Pick(scope) => self.pick_scope(scope, cx),
        }
    }

    /// The one whose changes are shown, or about to be.
    pub(super) fn shown_scope(&self) -> Scope {
        self.scopes.picked.unwrap_or(self.inspector_snap.scope)
    }

    fn pick_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.scopes.menu = None;
        let shown = move |app: &mut Self, cx: &mut Context<Self>| {
            app.reviews.scroll.set_offset(Default::default());
            let snap = &app.inspector_snap;
            if snap.scope != scope && !snap.elsewhere && !snap.no_git {
                let name = scope_name(scope, app.lang);
                let said = match app.lang {
                    Lang::Zh => format!("不知道「{name}」从哪里开始"),
                    _ => format!("It isn't known where “{name}” begins"),
                };
                app.flash_banner(said, cx);
            }
        };
        self.show_scope(scope, shown, cx);
    }

    /// Reads the changes of `scope`, which the open session keeps, and does `then` once they show.
    pub(super) fn show_scope(
        &mut self,
        scope: Scope,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.active_pane() {
            self.starts.set_scope(pane, scope);
        }
        self.scopes.picked = Some(scope);
        self.picked = None;
        clear_change_selection(None);
        self.refresh_inspector_then(then, cx);
        cx.notify();
    }

    /// Opens the changes of a scope, as its command does.
    pub(super) fn open_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.inspector_open = true;
        self.inspector_tab = InspectorTab::Changes;
        self.reviews.page = None;
        self.pick_scope(scope, cx);
    }

    /// Whether the open menu took a key.
    pub(super) fn on_scope_menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(marked) = self.scopes.menu else { return false };
        let all = scopes_of(&self.inspector_snap);
        let count = all.len();
        match key {
            "up" => self.scopes.menu = Some(Some(marked.map_or(count - 1, |at| (at + count - 1) % count))),
            "down" => self.scopes.menu = Some(Some(marked.map_or(0, |at| (at + 1) % count))),
            "enter" => match marked.and_then(|at| all.get(at)) {
                Some(scope) => self.pick_scope(*scope, cx),
                None => self.scopes.menu = None,
            },
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Closes the menu when what opened it is gone, or something else came up.
    pub(super) fn settle_scope_menu(&mut self) {
        let is_there = self.shows_changes()
            && self.reviews.page.is_none()
            && !self.inspector_snap.when.is_empty()
            && self.active_modal == ActiveModal::None
            && self.viewer.is_none()
            && self.sidebar_context_menu.is_none()
            && self.text_menu.is_none()
            && self.spaces.open.is_none()
            && !self.model_menu_open
            && !self.effort_menu_open;
        if !is_there {
            self.scopes.menu = None;
        }
    }
}
