//! What is on either side of the conversation: the sidebar, and the panel with changes and files.

use std::sync::Arc;

use gpui::{AnyWindowHandle, ClipboardItem, Context, Div, Window};
use karas_core::bots::memory::Memory;
use karas_core::bots::workspace::{BOT_COLORS, BOT_MASCOTS, KarasBot};
use karas_core::system::i18n::tr;

use crate::app::{ActiveModal, KarasApp, app_callbacks, defer_app, defer_win};
use crate::chat::composer_extras::ComposerDraft;
use crate::command::Command;
use crate::content::chat_selection::clear_change_selection;
use crate::inspector::files_panel::{FilesPanelCallbacks, FilesPanelProps, InspectorTab, ScopeProps, render_files_panel};
use crate::platform::opening::{self, Kind};
use crate::settings::settings_modal::SettingsPage;
use crate::sidebar::{SidebarCallbacks, SidebarViewData, render_sidebar};

impl KarasApp {
    pub(super) fn view_sidebar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let (th, lang) = (self.theme, self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        let cb_app = app_callbacks(&e, &acx);
        let wh = window.window_handle();
        let pinned_set = self.activity.pinned_set();
        let mut draft_set = self.composer_mem.draft_pane_ids();
        // What only waits for a word isn't sent either.
        let held = self.outbox.waiting().into_iter().filter(|(_, held)| *held);
        draft_set.extend(held.map(|(address, _)| format!("hc:{address}")));
        let topic_shown = self.topics.is_shown();
        let search_q = match self.search_open {
            true => self.search_input.read(cx).text().to_string(),
            false => String::new(),
        };
        let cb = SidebarCallbacks {
            on_toggle_search: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move || {
                    defer_win(&acx, wh, &e, |a, win, cx| a.run(Command::Search, win, cx));
                })
            },
            on_select_workspace: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |ws| {
                    defer_app(&acx, &e, move |a, cx| a.pick_workspace(ws, cx));
                })
            },
            on_space_menu: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |opener| {
                    defer_win(&acx, wh, &e, move |a, win, cx| a.toggle_space_menu(opener, win, cx));
                })
            },
            on_toggle_bots_section: cb_app(|a, cx| {
                a.bots_collapsed = !a.bots_collapsed;
                cx.notify();
            }),
            on_toggle_bot_expand: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |bid| {
                    defer_app(&acx, &e, move |a, cx| {
                        if !a.expanded_bots.remove(&bid) {
                            a.expanded_bots.insert(bid);
                        }
                        cx.notify();
                    });
                })
            },
            on_select_bot: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |bid| defer_app(&acx, &e, move |a, cx| a.select_bot(bid, cx)))
            },
            on_edit_bot: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |bid| {
                    defer_app(&acx, &e, move |a, cx| {
                        if let Some(b) = a.workspace.bots.iter().find(|b| b.id == bid).cloned() {
                            a.bot_draft = b.clone();
                            a.bot_is_new = false;
                            let memory = Memory::of(&b.id).map(|memory| memory.dir().to_path_buf());
                            a.bot_memory = memory.ok().filter(|dir| dir.is_dir());
                            a.bot_name_input.update(cx, |i, cx| i.set_text(b.name, cx));
                            a.bot_prompt_input
                                .update(cx, |i, cx| i.set_text(b.base_prompt, cx));
                            a.active_modal = ActiveModal::BotEditor;
                            cx.notify();
                        }
                    });
                })
            },
            on_new_bot: cb_app(|a, cx| {
                // One that no other bot has, as long as there are any.
                let taken = |id: &str| a.workspace.bots.iter().any(|b| b.mascot == id);
                let mascot = BOT_MASCOTS
                    .iter()
                    .find(|id| !taken(id))
                    .unwrap_or(&BOT_MASCOTS[0]);
                a.bot_draft = KarasBot {
                    id: format!("bot-{}", uuid::Uuid::new_v4()),
                    mascot: mascot.to_string(),
                    color: BOT_COLORS[0].to_string(),
                    ..Default::default()
                };
                a.bot_is_new = true;
                a.bot_memory = None;
                a.bot_name_input
                    .update(cx, |i, cx| i.set_text(String::new(), cx));
                a.bot_prompt_input
                    .update(cx, |i, cx| i.set_text(String::new(), cx));
                a.active_modal = ActiveModal::BotEditor;
                cx.notify();
            }),
            on_new_bot_worker: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |bid| {
                    defer_app(&acx, &e, move |a, cx| {
                        let back = ComposerDraft::default();
                        a.launch_bot_session(bid, false, String::new(), back, cx);
                    });
                })
            },
            on_select_pane: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid| defer_app(&acx, &e, move |a, cx| a.select_pane(pid, cx)))
            },
            on_archive_pane: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid| defer_app(&acx, &e, move |a, cx| a.archive_by_hand(&pid, cx)))
            },
            on_list_archived: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |bot| {
                    defer_win(&acx, wh, &e, move |a, win, cx| a.list_archived(bot, win, cx));
                })
            },
            on_close_pane: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid| {
                    defer_win(&acx, wh, &e, move |a, win, cx| {
                        a.ask_to_close(&pid, win, cx)
                    });
                })
            },
            on_rename_pane: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid| {
                    defer_app(&acx, &e, move |a, cx| a.ask_for_name(&pid, cx));
                })
            },
            on_move_pane: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid, bot_id| {
                    defer_app(&acx, &e, move |a, cx| a.move_pane(pid, bot_id, cx));
                })
            },
            on_put_in_workspace: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid, name| {
                    defer_app(&acx, &e, move |a, cx| a.put_in_workspace(&pid, name, cx));
                })
            },
            on_new_chat: cb_app(|a, cx| {
                let folder = a.workspace_folder().unwrap_or_else(|| a.start_folder());
                a.open_new_chat(Some(folder), cx);
            }),
            on_open_settings: cb_app(|a, cx| {
                a.open_settings(SettingsPage::Home, cx);
            }),
            on_core_action: cb_app(KarasApp::run_core_action),
            on_update: cb_app(KarasApp::act_on_update),
            on_toggle_pin_pane: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid| {
                    defer_app(&acx, &e, move |a, cx| {
                        a.sidebar_context_menu = None;
                        a.activity.toggle_pin(&pid);
                        cx.notify();
                    });
                })
            },
            on_toggle_mute_pane: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid| {
                    defer_app(&acx, &e, move |a, cx| {
                        a.sidebar_context_menu = None;
                        a.activity.toggle_mute(&pid);
                        cx.notify();
                    });
                })
            },
            on_toggle_unread: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid| {
                    defer_app(&acx, &e, move |a, cx| a.toggle_unread(&pid, cx));
                })
            },
            on_reveal_pane_folder: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |cwd| {
                    defer_app(&acx, &e, move |a, cx| {
                        a.sidebar_context_menu = None;
                        opening::open(Kind::Folder, &cwd);
                        cx.notify();
                    });
                })
            },
            on_copy_pane_cwd: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |cwd| {
                    defer_app(&acx, &e, move |a, cx| {
                        a.sidebar_context_menu = None;
                        cx.write_to_clipboard(ClipboardItem::new_string(cwd));
                        let copied = tr(a.lang, "Copied folder path", "已复制目录路径");
                        a.flash_banner(copied.to_string(), cx);
                    });
                })
            },
            on_open_pane_context: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |pid, x, y| {
                    defer_app(&acx, &e, move |a, cx| {
                        a.sidebar_context_menu = Some((pid, x, y));
                        cx.notify();
                    });
                })
            },
            on_start_resize: cb_app(|a, cx| {
                a.resizing_sidebar = true;
                cx.notify();
            }),
            on_topic: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |action| {
                    defer_win(&acx, wh, &e, move |a, win, cx| {
                        a.on_topic_action(action, win, cx);
                    });
                })
            },
        };

        // A search goes through all.
        let picked = self.selected_workspace().filter(|_| search_q.trim().is_empty());
        let (workspaces, topics) = (self.workspace_tabs(), self.topics_in(picked));
        let archived = self.archived_counts(picked);
        let numbered = if self.cmd_held { self.sessions_in_view() } else { Vec::new() };
        render_sidebar(SidebarViewData {
            cfg: &self.cfg,
            theme: th,
            lang,
            snapshot: self.sessions.snapshot(),
            core: self.core_notice(),
            update: Some(&self.update).filter(|update| update.is_news()),
            bots: &self.workspace.bots,
            partition: &self.partition,
            archived: &archived,
            kept_by: &self.archive.kept_by,
            open_archived: self.open_archived_of().filter(|_| !topic_shown),
            active_pane_id: self.active_pane_id.as_deref().filter(|_| !topic_shown),
            active_bot_id: self.active_bot_id.as_deref().filter(|_| !topic_shown),
            topics: &topics,
            active_topic: self.topics.open.as_deref(),
            viewport_h: f32::from(window.viewport_size().height),
            workspaces: &workspaces,
            selected_workspace: picked,
            search_open: self.search_open,
            search_query: &search_q,
            search_input: self.search_input.clone(),
            numbered: &numbered,
            exits: &self.exits,
            pinned_panes: &pinned_set,
            dialog_open: self.active_modal != ActiveModal::None,
            muted_panes: self.activity.muted_set(),
            unread_panes: self.activity.unread_set(),
            draft_panes: &draft_set,
            bots_collapsed: self.bots_collapsed,
            expanded_bots: &self.expanded_bots,
            scroll_handle: self.sidebar_scroll_handle.clone(),
            active_row: self.sidebar_active_row.clone(),
            places: &self.spaces.places,
            space_menu: self.spaces.open,
            cb,
        })
    }

    pub(super) fn view_files_panel(&self, insp_w: f32, wh: AnyWindowHandle, cx: &Context<Self>) -> Div {
        if !self.shows_changes() {
            // It would be copied without being seen.
            clear_change_selection(None);
        }
        let (th, lang) = (self.theme, self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        let acts = app_callbacks(&e, &acx);
        render_files_panel(FilesPanelProps {
            snap: &self.inspector_snap,
            tab: self.inspector_tab,
            expanded_dirs: &self.inspector_expanded_dirs,
            open_diffs: &self.inspector_diffs_open,
            picked: self.picked.as_ref(),
            can_review: self.can_review(),
            selection_bar: self.exits.here.change_selection.shown(),
            review: self.review_props(self.review_acts(wh, cx), cx),
            scope: ScopeProps {
                scope: self.shown_scope(),
                is_loading: self.scopes.picked.is_some(),
                menu: self.exits.scope_menu.shown().map(|(row, is_gone)| (*row, is_gone)),
                on: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |act| {
                        defer_win(&acx, wh, &e, move |a, window, cx| a.act_on_scope(act, window, cx));
                    })
                },
            },
            scroll: self.reviews.scroll.clone(),
            browser: self.browser.clone().filter(|_| self.inspector_open),
            width: insp_w,
            lang,
            theme: th,
            cb: FilesPanelCallbacks {
                on_switch_tab: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |tab| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.inspector_tab = tab;
                            if tab == InspectorTab::Browser {
                                if let Some(browser) = &a.browser {
                                    browser.update(cx, |b, cx| b.find_servers(cx));
                                }
                            } else {
                                a.refresh_inspector(cx);
                            }
                            cx.notify();
                        });
                    })
                },
                on_set_diff_open: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |path, open| {
                        defer_app(&acx, &e, move |a, cx| a.set_diff_open(path, open, cx));
                    })
                },
                on_toggle_dir: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |dir| {
                        defer_app(&acx, &e, move |a, cx| {
                            if !a.inspector_expanded_dirs.remove(&dir) {
                                a.inspector_expanded_dirs.insert(dir);
                            }
                            a.refresh_inspector(cx);
                            cx.notify();
                        });
                    })
                },
                on_open_file: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |path| {
                        defer_app(&acx, &e, move |a, cx| {
                            if path.is_none() {
                                a.inspector_snap.file = None;
                            }
                            a.inspector_file = path;
                            a.refresh_inspector(cx);
                            cx.notify();
                        });
                    })
                },
                on_copy_path: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |path| {
                        defer_app(&acx, &e, move |a, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(path));
                            let copied = tr(a.lang, "Copied path", "已复制路径").to_string();
                            a.flash_banner(copied, cx);
                        });
                    })
                },
                on_pick: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |path, row, begins| {
                        defer_app(&acx, &e, move |a, cx| a.pick_lines(path, row, begins, cx));
                    })
                },
                on_refresh: acts(|a, cx| {
                    a.picked = None;
                    clear_change_selection(None);
                    a.refresh_inspector(cx);
                }),
                on_start_resize: acts(|a, cx| {
                    a.resizing_inspector = true;
                    cx.notify();
                }),
            },
        })
    }
}
