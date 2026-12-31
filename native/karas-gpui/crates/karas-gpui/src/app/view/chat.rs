//! The conversation or the terminal, or both, and the header above.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, AnyWindowHandle, ClipboardItem, Context, Div, Focusable, MouseButton, Window, div,
    prelude::*,
};
use karas_core::i18n::tr;
use karas_core::models::{effort_switch_command, model_switch_command};
use karas_core::openui::build_openui_submit_payload;

use crate::app::sends::{Answer, Origin};
use crate::app::{KarasApp, app_callbacks, defer_app, defer_win};
use crate::chat_selection::selected_text;
use crate::chat_view::{
    ActiveSurface, ChatBodyCallbacks, ChatBodyProps, ChatHeaderProps,
    render_chat_body, render_chat_header,
};
use crate::mark::Key;
use crate::motion::FOLD;
use crate::openui_view::{OpenUiRenderProps, render_card_dock, render_openui_block};
use crate::picture_viewer::notes::Desk;
use crate::side_chat::quote_block;

impl KarasApp {
    pub(super) fn view_header(&self, wh: AnyWindowHandle, cx: &Context<Self>) -> Div {
        let (th, lang) = (self.theme, self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        let cb_app = app_callbacks(&e, &acx);
        render_chat_header(ChatHeaderProps {
            pane: self.active_pane(),
            bot: self.active_bot(),
            surface: self.shown_surface(),
            inspector_open: self.inspector_open,
            can_go_back: !self.nav_back.is_empty(),
            can_go_forward: !self.nav_fwd.is_empty(),
            theme: th,
            lang,
            on_nav_back: cb_app(|a, cx| a.go_back(cx)),
            on_nav_forward: cb_app(|a, cx| a.go_forward(cx)),
            on_switch_surface: {
                let (e, acx) = (e.clone(), acx.clone());
                Arc::new(move |surf| {
                    defer_win(&acx, wh, &e, move |a, win, cx| a.switch_surface(surf, win, cx));
                })
            },
        })
    }

    pub(super) fn view_main(&mut self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let (th, lang) = (self.theme, self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        let cb_app = app_callbacks(&e, &acx);
        let wh = window.window_handle();
        let active_pane = self.active_pane().cloned();
        let active_bot = self.active_bot().cloned();
        let launch = self.active_launch();

        type OnChange = Arc<dyn Fn(String, String, serde_json::Value)>;
        type OnSubmit = Arc<
            dyn Fn(String, usize, Option<String>, String, BTreeMap<String, serde_json::Value>),
        >;
        let on_openui_change: OnChange = {
            let (e, acx) = (e.clone(), acx.clone());
            Arc::new(move |form_key, field, val| {
                defer_app(&acx, &e, move |a, cx| {
                    a.openui_form_state.entry(form_key).or_default().insert(field, val);
                    cx.notify();
                });
            })
        };
        let on_openui_submit: OnSubmit = {
            let (e, acx) = (e.clone(), acx.clone());
            Arc::new(move |msg_id, block_line, form, label, values| {
                defer_app(&acx, &e, move |a, cx| {
                    if !a.is_awake(cx) {
                        return;
                    }
                    let key = format!("{msg_id}:{block_line}");
                    a.submitted_openui.insert(key.clone());
                    let payload = build_openui_submit_payload(
                        &msg_id,
                        block_line,
                        form.as_deref(),
                        &label,
                        &values,
                    );
                    let Some(address) = a.active_pane().map(|p| p.address.clone()) else {
                        return;
                    };
                    a.scroll_chat_to_bottom();
                    a.send_message(&address, payload, Vec::new(), Origin::Form(key), cx);
                });
            })
        };
        match self.shown_surface() {
            ActiveSurface::Terminal => {
                let dock = self.docked_cards().map(|(id, cards)| {
                    let none = BTreeMap::new();
                    let cards = cards.iter().map(|(block_line, node)| {
                        let form_key = format!("{id}:{block_line}");
                        let props = OpenUiRenderProps {
                            values: self.openui_form_state.get(&form_key).unwrap_or(&none),
                            form_key,
                            message_id: id.to_string(),
                            block_line: *block_line,
                            theme: th,
                            lang,
                            submitted: false,
                            on_change: on_openui_change.clone(),
                            on_submit: on_openui_submit.clone(),
                        };
                        render_openui_block(node, &props)
                    });
                    let (e, acx, id) = (e.clone(), acx.clone(), id.to_string());
                    render_card_dock(cards.collect(), th, lang, move || {
                        let id = id.clone();
                        defer_app(&acx, &e, move |a, cx| {
                            a.closed_cards.insert(id);
                            cx.notify();
                        });
                    })
                });
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children(dock)
                    .child(div().flex_1().min_h_0().w_full().child(self.terminal_view.clone()))
                    .into_any_element()
            }
            ActiveSurface::Chat | ActiveSurface::Split => {
                let m_query = self.model_search_input.read(cx).text().to_string();
                let find_q = self.chat_find_input.read(cx).text().to_string();
                let composer_txt = self.composer_input.read(cx).text().to_string();
                let slash_matches = self.slash_matches(&composer_txt);
                let file_mentions = if slash_matches.is_empty() {
                    self.active_file_mentions(&composer_txt)
                } else {
                    Vec::new()
                };
                let commands = (!slash_matches.is_empty()).then(|| (slash_matches, self.slash_idx));
                self.exits.here.commands.follow(commands, FOLD, cx);
                let files = (!file_mentions.is_empty()).then(|| (file_mentions, self.file_mention_idx));
                self.exits.here.files.follow(files, FOLD, cx);
                let cb = ChatBodyCallbacks {
                    on_set_open: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |key, open| {
                            defer_app(&acx, &e, move |a, cx| a.set_block_open(key, open, cx));
                        })
                    },
                    on_toggle_todos: cb_app(KarasApp::toggle_todos),
                    on_send: cb_app(|a, cx| a.send_composer(cx)),
                    on_interrupt: cb_app(|a, cx| a.stop_session(cx)),
                    on_close_ended: cb_app(|a, cx| {
                        if let Some(id) = a.active_pane_id.clone() {
                            a.close_ended(&id, cx);
                        }
                    }),
                    on_open_session: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |id| {
                            defer_app(&acx, &e, move |a, cx| a.select_pane(id, cx));
                        })
                    },
                    on_dictate: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |on| {
                            defer_app(&acx, &e, move |a, cx| {
                                if on {
                                    a.start_dictation(cx);
                                } else {
                                    a.stop_dictation(cx);
                                }
                            });
                        })
                    },
                    on_attach_file: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_app(&acx, &e, |a, cx| {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: true,
                                    prompt: Some(
                                        tr(a.lang, "Attach files", "选择附件").into(),
                                    ),
                                });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await {
                                        let _ = this.update(cx, |app, cx| app.attach_files(paths, cx));
                                    }
                                })
                                .detach();
                            });
                        })
                    },
                    on_remove_attachment: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |idx| {
                            defer_app(&acx, &e, move |a, cx| {
                                if idx < a.attachments.len() {
                                    a.attachments.remove(idx);
                                    cx.notify();
                                }
                            });
                        })
                    },
                    on_notes: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |act| defer_app(&acx, &e, move |a, cx| a.act_on_notes(act, cx)))
                    },
                    on_toggle_model_menu: cb_app(|a, cx| {
                        a.model_menu_open = !a.model_menu_open;
                        a.effort_menu_open = false;
                        if a.model_menu_open {
                            a.ensure_active_models_loaded(cx);
                        }
                        cx.notify();
                    }),
                    on_select_model: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |mid| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.model_menu_open = false;
                                let Some(pane) = a.active_pane() else {
                                    a.start_model = mid;
                                    return cx.notify();
                                };
                                if let Some(cmd) = model_switch_command(pane.display_agent(), &mid) {
                                    a.send_slash_command(cmd, cx);
                                }
                            });
                        })
                    },
                    on_toggle_effort_menu: cb_app(|a, cx| {
                        a.effort_menu_open = !a.effort_menu_open;
                        a.model_menu_open = false;
                        cx.notify();
                    }),
                    on_select_effort: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |lvl| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.effort_menu_open = false;
                                let Some(pane) = a.active_pane() else {
                                    a.start_effort = lvl;
                                    return cx.notify();
                                };
                                if let Some(cmd) = effort_switch_command(pane.display_agent(), &lvl) {
                                    a.send_slash_command(cmd, cx);
                                }
                            });
                        })
                    },
                    on_openui_change,
                    on_openui_submit,
                    on_copy_code: {
                        let acx = acx.clone();
                        Arc::new(move |code| {
                            acx.spawn(async move |cx| {
                                let _ = cx.update(|cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(code));
                                });
                            })
                            .detach();
                        })
                    },
                    on_open_lightbox: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |item| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.open_picture(item, Desk::Composer(a.composer_key()), cx);
                            });
                        })
                    },
                    on_new_chat_cta: cb_app(|a, cx| a.open_new_chat(None, cx)),
                    on_core_action: cb_app(KarasApp::run_core_action),
                    on_open_terminal: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                a.switch_surface(ActiveSurface::Terminal, win, cx);
                            });
                        })
                    },
                    on_load_earlier: cb_app(|a, cx| {
                        a.chat_visible_limit = a.chat_visible_limit.saturating_add(120);
                        a.chat_pinned_bottom = false;
                        let kept = a.feed.snapshot.items.len();
                        if a.feed.snapshot.total_items > kept {
                            a.reread_main_feed(cx);
                        }
                        cx.notify();
                    }),
                    on_jump_to_latest: cb_app(|a, cx| {
                        a.smooth_scroll_chat_to_bottom(cx);
                    }),
                    on_feed_scroll: cb_app(|a, cx| {
                        let was_pinned = a.chat_pinned_bottom;
                        a.sync_chat_pin_from_scroll();
                        if a.chat_pinned_bottom != was_pinned {
                            cx.notify();
                        }
                    }),
                    on_answer_prompt: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |opt_idx| {
                            defer_app(&acx, &e, move |a, cx| a.answer(Answer::Option(opt_idx), cx));
                        })
                    },
                    on_submit_prompt: cb_app(|a, cx| a.answer(Answer::Submit, cx)),
                    on_cancel_prompt: cb_app(|a, cx| a.answer(Answer::Cancel, cx)),
                    on_compact_context: cb_app(KarasApp::compact_session),
                    on_pick_slash_cmd: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |command| {
                            defer_win(&acx, wh, &e, move |a, win, cx| a.run_slash(command, win, cx));
                        })
                    },
                    on_find_prev: cb_app(|a, cx| {
                        a.chat_find_idx = a.chat_find_idx.saturating_sub(1);
                        a.scroll_to_active_chat_find_match(cx);
                        cx.notify();
                    }),
                    on_find_next: cb_app(|a, cx| {
                        a.chat_find_idx = a.chat_find_idx.saturating_add(1);
                        a.scroll_to_active_chat_find_match(cx);
                        cx.notify();
                    }),
                    on_find_close: cb_app(|a, cx| {
                        a.chat_find_open = false;
                        cx.notify();
                    }),
                    on_copy_message: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |msg_id, raw| {
                            defer_app(&acx, &e, move |a, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(raw));
                                let id_check = msg_id.clone();
                                a.copied_msg_id = Some(msg_id);
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(1600))
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        if app.copied_msg_id.as_deref() == Some(id_check.as_str()) {
                                            app.copied_msg_id = None;
                                            cx.notify();
                                        }
                                    });
                                })
                                .detach();
                                cx.notify();
                            });
                        })
                    },
                    on_quote_message: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |raw| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                let excerpt: String =
                                    raw.lines().take(4).collect::<Vec<_>>().join("\n");
                                a.quote_into_composer(&quote_block(&excerpt), win, cx);
                            });
                        })
                    },
                    on_quote_selection: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| a.quote_selection(win, cx));
                        })
                    },
                    on_side_chat_selection: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                a.open_side_chat(selected_text(), win, cx);
                            });
                        })
                    },
                    on_resend_message: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |raw| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                if a.edited().is_some() {
                                    let first = tr(
                                        a.lang,
                                        "Save or cancel the queued message you are editing first",
                                        "请先保存或取消正在编辑的排队消息",
                                    );
                                    return a.flash_banner(first.to_string(), cx);
                                }
                                a.composer_input
                                    .update(cx, |inp, cx| inp.set_text(raw, cx));
                                let fh = a.composer_input.read(cx).focus_handle(cx);
                                win.focus(&fh, cx);
                                cx.notify();
                            });
                        })
                    },
                    on_press_edge: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |side, x, clicks| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.press_column_edge(side, x, clicks, win, cx);
                            });
                        })
                    },
                    on_wheel_up: {
                        let follow = self.chat_follow_until.clone();
                        let unpin = cb_app(|a, cx| {
                            if a.chat_pinned_bottom {
                                a.chat_pinned_bottom = false;
                                cx.notify();
                            }
                        });
                        Arc::new(move || {
                            // At once: a frame drawn before the app hears of it would go back to
                            // the end.
                            follow.set(None);
                            unpin();
                        })
                    },
                    on_drop_paths: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |paths| {
                            defer_app(&acx, &e, move |a, cx| a.attach_files(paths, cx));
                        })
                    },
                    on_send_queued_now: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |id| {
                            defer_app(&acx, &e, move |a, cx| a.send_queued_now(&id, cx));
                        })
                    },
                    on_remove_queued: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |id| {
                            defer_app(&acx, &e, move |a, cx| a.remove_queued(&id, cx));
                        })
                    },
                    on_review: self.review_acts(wh, cx),
                    on_edit_queued: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |id| {
                            defer_win(&acx, wh, &e, move |a, win, cx| a.edit_queued(&id, win, cx));
                        })
                    },
                    on_cancel_edit: cb_app(KarasApp::cancel_edit),
                    on_resume_queue: cb_app(|a, cx| a.resume_queue(cx)),
                    on_pick_file_mention: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |path| {
                            defer_app(&acx, &e, move |a, cx| a.insert_file_mention(&path, cx));
                        })
                    },
                };

                let active_pane = active_pane.clone().or_else(|| self.bot_pane());
                let starting = self
                    .active_bot_id
                    .as_ref()
                    .filter(|_| self.active_pane_id.is_none())
                    .and_then(|id| self.starting_bots.get(id));
                let waking = self.told_on_waking().filter(|text| !text.is_empty()).map(str::to_string);
                let queue = self.queue_view();
                let composer_has_text = !self.composer_input.read(cx).text().trim().is_empty();
                let composer_focused = self.composer_input.read(cx).focus_handle(cx).is_focused(window);
                let working_elapsed_secs = active_pane.as_ref().and_then(|pn| {
                    if pn.status == "working" {
                        Some(
                            self.sessions
                                .working_since(&pn.id)
                                .map(|t| t.elapsed().as_secs())
                                .unwrap_or(0),
                        )
                    } else {
                        None
                    }
                });
                let cur_cwd = active_pane
                    .as_ref()
                    .and_then(|pn| pn.local_folder())
                    .unwrap_or("");
                if !cur_cwd.is_empty() && self.cached_git_branch.0 != cur_cwd {
                    let br = karas_core::transcript::git_branch_of(Path::new(cur_cwd));
                    self.cached_git_branch = (cur_cwd.to_string(), br);
                }
                let cached_branch_ref = if !cur_cwd.is_empty() && self.cached_git_branch.0 == cur_cwd {
                    Some(self.cached_git_branch.1.as_str())
                } else {
                    None
                };
                let chat_el = render_chat_body(ChatBodyProps {
                    cfg: &self.cfg,
                    theme: th,
                    lang,
                    svg_renderer: cx.svg_renderer(),
                    core: self.core_notice().filter(|_| !self.sessions.snapshot().online),
                    pane: active_pane.as_ref(),
                    bot: active_bot.as_ref(),
                    sessions: self.sessions.snapshot(),
                    workspace: &self.workspace,
                    transcript: &self.feed.snapshot,
                    sent: self.sent_message().or(starting.map(String::as_str)).or(waking.as_deref()),
                    transcript_loading: self.feed.loading(),
                    shown_seq: self.feed.shown_seq,
                    launch: &launch,
                    chat_scroll_handle: self.chat_scroll_handle.clone(),
                    model_list_scroll: self.model_list_scroll.clone(),
                    cached_git_branch: cached_branch_ref,
                    chat_pinned_bottom: self.chat_pinned_bottom,
                    column: self.chat_column.clone(),
                    column_dragged: self.column_drag.is_some(),
                    visible_limit: self.chat_visible_limit,
                    pending_prompt: self.asked().map(|asked| &asked.prompt),
                    exits: &self.exits,
                    open_state: &self.open_state,
                    agent_steps: &self.feed.agent_steps,
                    running_commands: &self.feed.running,
                    openui_form_state: &self.openui_form_state,
                    submitted_openui: &self.submitted_openui,
                    composer_input: self.composer_input.clone(),
                    composer_has_text,
                    composer_focused,
                    dictating: self.dictation.is_some(),
                    working_elapsed_secs,
                    told: starting.is_some() || waking.is_some() || self.is_open_told(),
                    model_search_input: self.model_search_input.clone(),
                    model_search_query: &m_query,
                    model_menu_open: self.model_menu_open,
                    effort_menu_open: self.effort_menu_open,
                    find_open: self.chat_find_open,
                    find_input: self.chat_find_input.clone(),
                    find_query: &find_q,
                    find_active_idx: self.chat_find_idx,
                    copied_msg_id: self.copied_msg_id.as_deref(),
                    queue: &queue,
                    edited: self.edited(),
                    edited_review: self.edited_review(),
                    unsent: active_pane
                        .as_ref()
                        .filter(|p| p.ended.is_some())
                        .map(|p| self.unsent_words(&p.id, cx)),
                    attachments: &self.attachments,
                    notes: &self.notes.here,
                    follows: self.notes.follows.as_ref(),
                    removed_notes: self.notes.removed_here(),
                    noted: &self.notes.sent,
                    cb,
                });
                // There the composer isn't shown, but has the focus, which shortcuts go by.
                let composer = self.composer_input.read(cx).focus_handle(cx);
                let chat_el = chat_el.when(active_pane.is_none(), |d| d.track_focus(&composer));
                if let Some(note) = self.view_archived_note(cx) {
                    let column = div().flex_1().min_w_0().min_h_0().flex().flex_col();
                    return column.child(note).child(chat_el).into_any_element();
                }
                if self.shown_surface() == ActiveSurface::Split {
                    let (e_sp, a_sp) = (e.clone(), acx.clone());
                    let split_pct = self.split_ratio.clamp(0.28, 0.72);
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_row()
                        .child(
                            div()
                                .w(gpui::relative(split_pct))
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .child(chat_el),
                        )
                        .child(
                            div()
                                .key("split-resize-handle")
                                .w(gpui::px(5.0))
                                .h_full()
                                .flex_shrink_0()
                                .flex()
                                .justify_center()
                                .cursor(gpui::CursorStyle::ResizeLeftRight)
                                .hover(move |s| s.bg(crate::theme::with_alpha(th.primary, 0.25)))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    defer_app(&a_sp, &e_sp, |a, cx| {
                                        a.resizing_split = true;
                                        cx.notify();
                                    });
                                })
                                .child(
                                    div()
                                        .w(gpui::px(1.0))
                                        .h_full()
                                        .bg(crate::theme::with_alpha(th.divider, 0.65)),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(self.terminal_view.clone()),
                        )
                        .into_any_element()
                } else {
                    chat_el.into_any_element()
                }
            }
        }
    }
}
