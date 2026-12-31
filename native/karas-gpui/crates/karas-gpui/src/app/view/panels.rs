//! What is on either side of the conversation: the sidebar, and the panel with changes and files.

use std::sync::Arc;

use gpui::{AnyWindowHandle, ClipboardItem, Context, Div, Window};
use karas_core::i18n::tr;
use karas_core::memory::Memory;
use karas_core::workspace::{BOT_COLORS, BOT_MASCOTS, KarasBot};

use crate::app::launch::Starter;
use crate::app::{ActiveModal, KarasApp, app_callbacks, defer_app, defer_win};
use crate::chat_selection::clear_change_selection;
use crate::composer_extras::ComposerDraft;
use crate::files_panel::{FilesPanelCallbacks, FilesPanelProps, InspectorTab, render_files_panel};
use crate::macos_chrome::open_external_path;
use crate::settings_modal::SettingsPage;
use crate::sidebar::{SidebarCallbacks, SidebarViewData, render_sidebar};

impl KarasApp {
    pub(super) fn view_sidebar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let (th, lang) = (self.theme, self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        let cb_app = app_callbacks(&e, &acx);
        let wh = window.window_handle();
        let pinned_set = self.activity.pinned_set();
        let mut draft_set = self.composer_mem.draft_pane_ids();
        // What was put away for a change isn't sent either.
        let edits = self.queue_edits.keys().filter(|id| self.active_pane_id.as_ref() != Some(id));
        draft_set.extend(edits.cloned());
        // Nor is what only waits for a word.
        let held = self.outbox.waiting().into_iter().filter(|(_, held)| *held);
        draft_set.extend(held.map(|(address, _)| format!("hc:{address}")));
        let topic_shown = self.topics.is_shown();
        let search_q = match self.search_open {
            true => self.search_input.read(cx).text().to_string(),
            false => String::new(),
        };
        let cb = SidebarCallbacks {
            on_toggle_search: cb_app(|a, cx| {
                a.toggle_search(cx);
                cx.notify();
            }),
            on_select_workspace: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |ws| {
                    defer_app(&acx, &e, move |a, cx| {
                        a.selected_workspace = ws;
                        cx.notify();
                    });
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
                        let starter = Starter::User(ComposerDraft::default());
                        a.launch_bot_session(bid, false, String::new(), starter, cx);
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
            on_new_chat: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |cwd| {
                    defer_app(&acx, &e, move |a, cx| a.open_new_chat(Some(cwd), cx));
                })
            },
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
                        open_external_path(&cwd);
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

        let archived = self.archived_counts();
        render_sidebar(SidebarViewData {
            cfg: &self.cfg,
            theme: th,
            lang,
            snapshot: self.sessions.snapshot(),
            core: self.core_notice(),
            update: Some(&self.update).filter(|update| update.is_news()),
            bots: &self.workspace.bots,
            trigger_notes: &self.triggers.notes,
            partition: &self.partition,
            archived: &archived,
            open_archived: self.open_archived_of().filter(|_| !topic_shown),
            active_pane_id: self.active_pane_id.as_deref().filter(|_| !topic_shown),
            active_bot_id: self.active_bot_id.as_deref().filter(|_| !topic_shown),
            topics: &self.topics.list,
            active_topic: self.topics.open.as_deref(),
            viewport_h: f32::from(window.viewport_size().height),
            selected_workspace: self.selected_workspace.as_deref(),
            search_open: self.search_open,
            search_query: &search_q,
            search_input: self.search_input.clone(),
            group_by_workspace: self.activity.group_by_workspace(),
            cmd_held: self.cmd_held,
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
            active_chip: self.sidebar_active_chip.clone(),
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
