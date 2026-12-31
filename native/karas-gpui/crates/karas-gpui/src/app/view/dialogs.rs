//! What opens over the window: dialogs, the command palette and pictures.

use std::sync::Arc;

use gpui::{AnyElement, AnyWindowHandle, Context, Pixels, div, prelude::*, px};
use karas_core::config::{
    KarasConfig, inspect_config, load_version_history, save_config_struct, save_config_text,
};
use karas_core::i18n::tr;
use karas_core::workspace::encode_avatar_file;

use crate::app::core_host::CoreJob;
use crate::app::{ActiveModal, KarasApp, app_callbacks, defer_app, defer_win};
use crate::dialog::{AROUND_BODY, dialog, form_footer, input_field};
use crate::macos_chrome::open_external_path;
use crate::motion::leaving;
use crate::rich_media::render_lightbox_modal;
use crate::settings_modal::{
    BackgroundPreview, BotEditorProps, CloseSessionProps, CommandPaletteProps, NewChatModalProps,
    SettingsModalCallbacks, SettingsModalProps, filter_palette_items, launchable_agents,
    render_bot_editor_modal, render_close_session_modal, render_command_palette_modal,
    render_new_chat_modal, render_settings_modal,
};
use crate::sidebar::pane_is_working;

impl KarasApp {
    /// The open dialog, above those on their way out but for the one that was opened over it.
    pub(super) fn view_dialogs(
        &self,
        wh: AnyWindowHandle,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let back = self.active_modal == ActiveModal::BotEditor;
        let mut layers: Vec<_> =
            self.exits.modals.iter().map(|(modal, exit)| (*modal, exit.is_leaving())).collect();
        layers.sort_by_key(|(modal, gone)| match gone {
            true if back && *modal == ActiveModal::Trigger => 2,
            true => 0,
            false => 1,
        });
        let layer = |(modal, gone)| {
            let dialog = self.view_dialog(modal, wh, height, cx)?;
            Some(leaving(("modal-leaving", modal as usize), gone, dialog))
        };
        layers.into_iter().filter_map(layer).collect()
    }

    fn view_dialog(
        &self,
        modal: ActiveModal,
        wh: AnyWindowHandle,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (th, lang) = (self.theme.plain(&self.cfg), self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        let cb_app = app_callbacks(&e, &acx);
        match modal {
            ActiveModal::None => None,
            ActiveModal::Settings => {
                let cb = SettingsModalCallbacks {
                    on_close: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_navigate: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |page, dir| {
                            defer_app(&acx, &e, move |a, cx| a.navigate_settings(page, dir, cx));
                        })
                    },
                    on_edit: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |change| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                a.mutate_config(win, cx, change);
                            });
                        })
                    },
                    on_toggle_versions: cb_app(|a, cx| {
                        a.settings_versions_open = !a.settings_versions_open;
                        if a.settings_versions_open {
                            a.version_history = load_version_history();
                        }
                        cx.notify();
                    }),
                    on_save_jsonc: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                let txt = a.jsonc_input.read(cx).text().to_string();
                                match inspect_config(&txt, a.lang) {
                                    Ok(parsed) => {
                                        let prev = a.cfg_raw.clone();
                                        if let Ok(mt) = save_config_text(&txt, Some(&prev)) {
                                            a.cfg = parsed;
                                            a.cfg_raw = txt.clone();
                                            a.last_valid_cfg_raw = txt;
                                            a.cfg_mtime = mt;
                                            a.version_history = load_version_history();
                                            a.external_cfg_error = None;
                                            a.jsonc_error = None;
                                            a.jsonc_saved_flash = true;
                                            a.recompute_theme(win, cx);
                                        }
                                    }
                                    Err(err) => {
                                        a.jsonc_error = Some(err);
                                        a.jsonc_saved_flash = false;
                                    }
                                }
                                cx.notify();
                            });
                        })
                    },
                    on_format_jsonc: cb_app(|a, cx| {
                        let txt = a.jsonc_input.read(cx).text().to_string();
                        match inspect_config(&txt, a.lang) {
                            Ok(parsed) => {
                                if let Ok(pretty) = serde_json::to_string_pretty(&parsed) {
                                    a.jsonc_error = None;
                                    a.jsonc_input.update(cx, |i, cx| {
                                        i.set_text(format!("{pretty}\n"), cx)
                                    });
                                }
                            }
                            Err(err) => a.jsonc_error = Some(err),
                        }
                        cx.notify();
                    }),
                    on_restore_defaults: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_win(&acx, wh, &e, |a, win, cx| {
                                let def = KarasConfig::default();
                                let prev = a.cfg_raw.clone();
                                if let Ok((raw, mt)) = save_config_struct(&def, Some(&prev)) {
                                    a.cfg = def;
                                    a.cfg_raw = raw.clone();
                                    a.last_valid_cfg_raw = raw.clone();
                                    a.cfg_mtime = mt;
                                    a.version_history = load_version_history();
                                    a.external_cfg_error = None;
                                    a.jsonc_error = None;
                                    a.jsonc_saved_flash = true;
                                    a.jsonc_input.update(cx, |i, cx| i.set_text(raw, cx));
                                    a.recompute_theme(win, cx);
                                    cx.notify();
                                }
                            });
                        })
                    },
                    on_restore_version: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |hist_txt| {
                            defer_win(&acx, wh, &e, move |a, win, cx| {
                                if let Ok(parsed) = inspect_config(&hist_txt, a.lang) {
                                    let prev = a.cfg_raw.clone();
                                    if let Ok(mt) = save_config_text(&hist_txt, Some(&prev)) {
                                        a.cfg = parsed;
                                        a.cfg_raw = hist_txt.clone();
                                        a.last_valid_cfg_raw = hist_txt.clone();
                                        a.cfg_mtime = mt;
                                        a.version_history = load_version_history();
                                        a.external_cfg_error = None;
                                        a.jsonc_error = None;
                                        a.jsonc_saved_flash = true;
                                        a.settings_versions_open = false;
                                        a.jsonc_input
                                            .update(cx, |i, cx| i.set_text(hist_txt, cx));
                                        a.recompute_theme(win, cx);
                                    }
                                }
                                cx.notify();
                            });
                        })
                    },
                    on_update_core: cb_app(|a, cx| a.run_core_job(CoreJob::Update, cx)),
                    on_update: cb_app(KarasApp::act_on_update),
                    on_background: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |path| {
                            defer_win(&acx, wh, &e, move |a, win, cx| a.pick_background(path, win, cx));
                        })
                    },
                    on_background_drag: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |drag| {
                            defer_win(&acx, wh, &e, move |a, win, cx| a.drag_background(drag, win, cx));
                        })
                    },
                    on_phones: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |act| {
                            defer_win(&acx, wh, &e, move |a, win, cx| a.act_on_phones(act, win, cx));
                        })
                    },
                };
                Some(render_settings_modal(SettingsModalProps {
                    cfg: &self.cfg,
                    theme: th,
                    lang,
                    page: self.settings_page,
                    page_seq: self.settings_page_seq,
                    page_dir: self.settings_page_dir,
                    versions_open: self.settings_versions_open,
                    versions_shown: self.exits.versions.shown().is_some(),
                    fonts: &self.fonts,
                    font_search: self.font_search_input.clone(),
                    font_query: self.font_search_input.read(cx).text(),
                    phones: &self.phones,
                    phones_summary: self.phones_summary(),
                    phone_digits: self.phones.digits.read(cx).text(),
                    jsonc_input: self.jsonc_input.clone(),
                    jsonc_error: self.jsonc_error.as_deref(),
                    jsonc_saved_flash: self.jsonc_saved_flash,
                    history: &self.version_history,
                    core: &self.core,
                    core_version: &self.sessions.snapshot().core_version,
                    update: &self.update,
                    background: BackgroundPreview {
                        laid: self.laid_background(),
                        missing: self.background.missing,
                        dragging: self.background_drag.is_some(),
                        ground: self.theme.ground_fill(&self.cfg),
                        main: self.theme.main_fill(&self.cfg),
                    },
                    cb,
                }))
            }
            ActiveModal::BotEditor => {
                let on_delete = (!self.bot_is_new).then(|| {
                    let (e, acx) = (e.clone(), acx.clone());
                    let del_id = self.bot_draft.id.clone();
                    Arc::new(move || {
                        let id = del_id.clone();
                        defer_app(&acx, &e, move |a, cx| {
                            if a.change_workspace(cx, |wf| wf.remove_bot(&id)) {
                                a.forget_triggers_of(&id, cx);
                            }
                            if a.active_bot().is_none() {
                                a.active_bot_id = None;
                            }
                            a.active_modal = ActiveModal::None;
                            cx.notify();
                        });
                    }) as Arc<dyn Fn() + 'static>
                });
                Some(render_bot_editor_modal(BotEditorProps {
                    draft: &self.bot_draft,
                    is_new: self.bot_is_new,
                    ready: !self.bot_name_input.read(cx).text().trim().is_empty(),
                    name_input: self.bot_name_input.clone(),
                    prompt_input: self.bot_prompt_input.clone(),
                    most_height: height - px(AROUND_BODY),
                    triggers: (!self.bot_is_new).then(|| self.view_bot_triggers(cx)),
                    theme: th,
                    lang,
                    on_close: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_open_memory: self.bot_memory.clone().map(|dir| {
                        Arc::new(move || open_external_path(&dir.to_string_lossy())) as Arc<dyn Fn()>
                    }),
                    on_pick_avatar: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move || {
                            defer_app(&acx, &e, |a, cx| {
                                let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: Some(
                                        tr(a.lang, "Select Bot Avatar", "选择机器人头像").into(),
                                    ),
                                });
                                cx.spawn(async move |this, cx| {
                                    let Ok(Ok(Some(paths))) = rx.await else {
                                        return;
                                    };
                                    let Some(p) = paths.into_iter().next() else {
                                        return;
                                    };
                                    let encoded = cx
                                        .background_executor()
                                        .spawn(async move { encode_avatar_file(&p) })
                                        .await;
                                    let _ = this.update(cx, |app, cx| match encoded {
                                        Ok(data_url) => {
                                            app.bot_draft.avatar = data_url;
                                            cx.notify();
                                        }
                                        Err(err) => app.flash_error(err, cx),
                                    });
                                })
                                .detach();
                            });
                        })
                    },
                    on_set_preset: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |mascot| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.bot_draft.avatar.clear();
                                a.bot_draft.image.clear();
                                a.bot_draft.mascot = mascot;
                                cx.notify();
                            });
                        })
                    },
                    on_set_color: {
                        let (e, acx) = (e.clone(), acx.clone());
                        Arc::new(move |col| {
                            defer_app(&acx, &e, move |a, cx| {
                                a.bot_draft.color = col;
                                cx.notify();
                            });
                        })
                    },
                    on_save: cb_app(|a, cx| a.save_bot(cx)),
                    on_delete,
                }))
            }
            ActiveModal::Trigger => self.view_trigger_form(height, cx),
            ActiveModal::NewChat => Some(render_new_chat_modal(NewChatModalProps {
                agents: &launchable_agents(&self.sessions.snapshot().installed_agents),
                selected: self.new_chat_sel,
                folder: &self.new_chat_cwd,
                many_folders: self.new_chat_folders().len() > 1,
                theme: th,
                lang,
                on_close: cb_app(|a, cx| {
                    a.active_modal = ActiveModal::None;
                    cx.notify();
                }),
                on_highlight: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |i| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.new_chat_sel = i;
                            cx.notify();
                        });
                    })
                },
                on_step_folder: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |dir| {
                        defer_app(&acx, &e, move |a, cx| a.step_new_chat_folder(dir, cx));
                    })
                },
                on_browse_folder: cb_app(|a, cx| {
                    let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: false,
                        prompt: Some(tr(a.lang, "Choose", "选择").into()),
                    });
                    cx.spawn(async move |this, cx| {
                        let Ok(Ok(Some(paths))) = rx.await else {
                            return;
                        };
                        let _ = this.update(cx, |app, cx| {
                            if let Some(path) = paths.first() {
                                app.new_chat_cwd = path.to_string_lossy().to_string();
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }),
                on_launch: {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |i| {
                        defer_app(&acx, &e, move |a, cx| a.launch_new_chat(i, cx));
                    })
                },
            })),
            ActiveModal::CloseSession => self.closing_pane.as_ref().map(|pane| {
                render_close_session_modal(CloseSessionProps {
                    title: &pane.conversation_title(),
                    working: pane_is_working(pane),
                    theme: th,
                    lang,
                    on_cancel: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_confirm: cb_app(|a, cx| a.close_asked_session(cx)),
                })
            }),
            ActiveModal::RenameSession => {
                let on_close = cb_app(|a, cx| {
                    a.active_modal = ActiveModal::None;
                    cx.notify();
                });
                let on_save = cb_app(|a, cx| a.rename_session(cx));
                let field = input_field("session-name", &self.session_name_input, th);
                let hint = tr(
                    lang,
                    "Phones and other computers show it too. Empty, its agent names it.",
                    "手机和其他电脑上也会显示。留空就由智能体自己起名。",
                );
                let hint = div().text_size(px(11.5)).text_color(th.muted_fg).child(hint);
                let body = vec![field.into_any_element(), hint.into_any_element()];
                let footer = form_footer(
                    ("rename-cancel", "rename-save"),
                    None,
                    tr(lang, "Save", "保存"),
                    true,
                    th,
                    lang,
                    on_close.clone(),
                    move |_, _, _| on_save(),
                );
                let title = tr(lang, "Rename session", "会话改名");
                Some(dialog("rename-session", title, body, footer, on_close, th))
            }
            ActiveModal::CommandPalette => {
                let pq = self.palette_input.read(cx).text().to_string();
                let all_items = self.build_palette_items();
                let filtered = filter_palette_items(&all_items, &pq);
                let (e_p, a_p) = (e.clone(), acx.clone());
                Some(render_command_palette_modal(CommandPaletteProps {
                    input: self.palette_input.clone(),
                    scroll: self.palette_scroll.clone(),
                    items: &filtered,
                    selected_idx: self.palette_idx,
                    theme: th,
                    lang,
                    on_close: cb_app(|a, cx| {
                        a.active_modal = ActiveModal::None;
                        cx.notify();
                    }),
                    on_pick: Arc::new(move |act| {
                        defer_win(&a_p, wh, &e_p, move |a, win, cx| {
                            a.execute_palette_action(act, win, cx);
                        });
                    }),
                }))
            }
        }
    }

    pub(super) fn view_lightbox(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let (th, lang) = (self.theme, self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        let cb_app = app_callbacks(&e, &acx);
        self.exits.lightbox.shown().map(|((item, zoom), gone)| {
            let picture = render_lightbox_modal(
                item,
                *zoom,
                th,
                lang,
                cb_app(|a, cx| {
                    a.lightbox_item = None;
                    a.lightbox_zoom = 1.0;
                    cx.notify();
                }),
                {
                    let (e, acx) = (e.clone(), acx.clone());
                    Arc::new(move |z| {
                        defer_app(&acx, &e, move |a, cx| {
                            a.lightbox_zoom = z;
                            cx.notify();
                        });
                    })
                },
            );
            leaving("lightbox-leaving", gone, picture)
        })
    }
}
