//! The settings: their window, what they change at once, and what comes in when the file changes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui::{AnyWindowHandle, Context, Window, div, prelude::*};
use karas_core::bots::workspace::{load_workspace, workspace_path};
use karas_core::system::config::{
    BackgroundImage, KarasConfig, inspect_config, load_config_checked, load_version_history, record_version,
    save_config_struct, save_config_text, settings_path,
};
use karas_core::system::i18n::{resolve_lang, tr};

use super::{ActiveModal, KarasApp, defer_app, defer_win};
use crate::chat::side_chat::side_font;
use crate::command::menu_bar;
use crate::settings::settings_modal::SettingsPage;
use crate::ui::background::{Background, Drag, Laid, Place, Source};
use crate::ui::mark::Key;
use crate::ui::motion::{REVEAL_CLOSE, come_and_go};
use crate::ui::theme::KarasTheme;
use crate::ui::trigger_icon;

impl KarasApp {
    pub(super) fn open_settings(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if self.active_modal != ActiveModal::Settings {
            self.editor_waits = self.active_modal == ActiveModal::BotEditor;
        }
        self.active_modal = ActiveModal::Settings;
        self.settings_page = page;
        self.settings_page_seq = self.settings_page_seq.wrapping_add(1);
        self.settings_page_dir = 0.0;
        self.settings_versions_open = false;
        self.jsonc_error = None;
        self.jsonc_saved_flash = false;
        let raw = self.cfg_raw.clone();
        self.jsonc_input.update(cx, |i, cx| i.set_text(raw, cx));
        cx.notify();
    }

    /// Closes the open dialog. What is changed in the editor of a bot isn't lost to the settings.
    pub(super) fn close_modal(&mut self) {
        self.active_modal = match self.active_modal {
            ActiveModal::Settings if self.editor_waits => ActiveModal::BotEditor,
            _ => ActiveModal::None,
        };
    }

    pub(super) fn navigate_settings(&mut self, page: SettingsPage, dir: f32, cx: &mut Context<Self>) {
        self.settings_page = page;
        self.settings_page_seq = self.settings_page_seq.wrapping_add(1);
        self.settings_page_dir = dir;
        self.settings_versions_open = false;
        self.jsonc_error = None;
        self.jsonc_saved_flash = false;
        match page {
            SettingsPage::Config => {
                let raw = self.cfg_raw.clone();
                self.jsonc_input.update(cx, |i, cx| i.set_text(raw, cx));
            }
            SettingsPage::Font(_) => {
                if self.fonts.is_empty() {
                    self.fonts = cx
                        .text_system()
                        .all_font_names()
                        .into_iter()
                        .filter(|n| !n.starts_with('.'))
                        .collect();
                }
                self.font_search_input.update(cx, |i, cx| i.clear(cx));
            }
            SettingsPage::Remote => self.show_remote_page(cx),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn composer_hint(&self) -> &'static str {
        match self.active_pane().is_some_and(|pane| pane.cut_off.is_some()) {
            true => tr(self.lang, "Goes once it is connected again…", "写下来，连上后再发…"),
            false => tr(self.lang, "Ask anything…", "输入消息…"),
        }
    }

    /// Takes the interface language from the settings, for what doesn't get it at every render.
    pub(super) fn apply_language(&mut self, cx: &mut Context<Self>) {
        let lang = resolve_lang(&self.cfg.language);
        self.lang = lang;
        for (input, text) in [
            (&self.composer_input, self.composer_hint()),
            (&self.side_input, tr(lang, "Ask on the side…", "在旁边问一句…")),
            (
                &self.topics.input,
                tr(lang, "Message everyone, @ calls a member…", "说点什么，@ 可以叫某个成员…"),
            ),
            (&self.reviews.comment_input, tr(lang, "Leave a comment", "写下评论")),
            (&self.reviews.opinion_input, tr(lang, "Leave a comment on the whole", "写下总体意见（可不写）")),
            (&self.search_input, tr(lang, "Filter chats…", "筛选会话…")),
            (&self.model_search_input, tr(lang, "Search models…", "搜索模型…")),
            (&self.spaces.input, tr(lang, "Filter workspaces…", "筛选工作区…")),
            (&self.font_search_input, tr(lang, "Search fonts…", "搜索字体…")),
            (&self.bot_name_input, tr(lang, "Bot name", "机器人名称")),
            (&self.session_name_input, tr(lang, "Named by its agent", "由智能体起名")),
            (
                &self.bot_prompt_input,
                tr(lang, "Optional default instructions…", "可选默认指令…"),
            ),
            (&self.remote.address, tr(lang, "Pairing code or SSH address", "配对码或 SSH 地址")),
            (&self.remote.account, tr(lang, "Anonymous if empty", "留空则匿名")),
            (&self.remote.password, tr(lang, "Optional", "可选")),
            (&self.chat_find_input, tr(lang, "Find in conversation…", "在会话中查找…")),
            (&self.palette_input, self.palette_hint()),
        ] {
            input.update(cx, |i, _| i.placeholder = text.into());
        }
        cx.set_menus(menu_bar(lang));
    }

    pub(super) fn recompute_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_language(cx);
        self.theme =
            KarasTheme::resolve(&self.cfg, window.appearance()).with_fonts(&self.cfg, cx.text_system());
        window.set_background_appearance(KarasTheme::window_background_appearance(&self.cfg));
        self.sync_traffic_lights(window);
        let th = self.theme;
        let cfg_clone = self.cfg.clone();
        self.terminal_view
            .update(cx, |tv, cx| tv.apply_config(&cfg_clone, th, cx));
        // What is typed is as large as what was said above it.
        let size = self.cfg.chat.font_size as f32;
        for (input, size) in [
            (&self.composer_input, size),
            (&self.side_input, side_font(&self.cfg.chat)),
            (&self.topics.input, size),
        ] {
            input.update(cx, |i, _| {
                i.set_font_size(size);
                i.apply_theme(&th);
            });
        }
        self.search_input.update(cx, |i, _| i.apply_theme(&th));
        self.chat_find_input.update(cx, |i, _| i.apply_theme(&th));
        if let Some(writing) = &self.notes.writing {
            writing.field.update(cx, |field, cx| field.apply_theme(&th, cx));
        }
        self.palette_input.update(cx, |i, _| i.apply_theme(&th));
        self.model_search_input.update(cx, |i, _| i.apply_theme(&th));
        self.spaces.input.update(cx, |i, _| i.apply_theme(&th));
        self.jsonc_input.update(cx, |i, _| i.apply_theme(&th));
        self.bot_name_input.update(cx, |i, _| i.apply_theme(&th));
        self.session_name_input.update(cx, |i, _| i.apply_theme(&th));
        self.bot_prompt_input.update(cx, |i, _| i.apply_theme(&th));
        for input in [&self.reviews.comment_input, &self.reviews.opinion_input] {
            input.update(cx, |i, _| i.apply_theme(&th));
        }
        for input in self.remote.inputs() {
            input.update(cx, |i, _| i.apply_theme(&th));
        }
        if let Some(browser) = &self.browser {
            let lang = self.lang;
            browser.update(cx, |b, cx| b.apply_theme(th, lang, cx));
        }
        // Code in the panel is coloured for the theme it was read under.
        self.inspector_stale = true;
    }

    pub(super) fn check_hot_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sp = settings_path();
        if let Ok(meta) = std::fs::metadata(&sp)
            && let Ok(mt) = meta.modified()
            && self.cfg_mtime != Some(mt)
        {
            let (res, raw, new_mt) = load_config_checked(self.lang);
            self.cfg_mtime = new_mt;
            match res {
                Ok(cfg) => {
                    if !self.last_valid_cfg_raw.is_empty() && self.last_valid_cfg_raw != raw {
                        record_version(&self.last_valid_cfg_raw);
                    }
                    trigger_icon::forget(cfg.triggers.iter().filter_map(|trigger| trigger.icon.as_deref()));
                    self.cfg = cfg;
                    self.cfg_raw = raw.clone();
                    self.last_valid_cfg_raw = raw.clone();
                    self.external_cfg_error = None;
                    self.jsonc_error = None;
                    self.version_history = load_version_history();
                    self.recompute_theme(window, cx);
                    if self.active_modal == ActiveModal::Settings
                        && self.settings_page == SettingsPage::Config
                    {
                        self.jsonc_input.update(cx, |inp, cx| inp.set_text(raw, cx));
                    }
                }
                Err(err) => {
                    log::warn!("settings.jsonc has a mistake: {err}");
                    // Keep last known good `self.cfg` intact so UI never flashes or resets!
                    if !self.last_valid_cfg_raw.is_empty() {
                        record_version(&self.last_valid_cfg_raw);
                        self.version_history = load_version_history();
                    }
                    self.cfg_raw = raw.clone();
                    self.external_cfg_error = Some(err.clone());
                    self.jsonc_error = Some(err);
                    if self.active_modal == ActiveModal::Settings
                        && self.settings_page == SettingsPage::Config
                    {
                        self.jsonc_input.update(cx, |inp, cx| inp.set_text(raw, cx));
                    }
                }
            }
            cx.notify();
        }

        let wp = workspace_path();
        if let Ok(meta) = std::fs::metadata(&wp)
            && let Ok(mt) = meta.modified()
            && self.workspace_mtime != Some(mt)
        {
            match load_workspace() {
                Ok((wf, mtime)) => self.take_workspace(wf, mtime, cx),
                Err(err) => {
                    // What was read last stays until the file is fixed.
                    self.workspace_mtime = Some(mt);
                    self.show_workspace_error(&err, cx);
                }
            }
            cx.notify();
        }
    }

    fn rollback_external_config_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let candidate = if !self.last_valid_cfg_raw.is_empty() {
            Some(self.last_valid_cfg_raw.clone())
        } else {
            self.version_history.first().map(|r| r.text.clone())
        };
        let Some(good_text) = candidate else {
            return;
        };
        if let Ok(parsed) = inspect_config(&good_text, self.lang)
            && let Ok(mt) = save_config_text(&good_text, None)
        {
            self.cfg = parsed;
            self.cfg_raw = good_text.clone();
            self.last_valid_cfg_raw = good_text.clone();
            self.cfg_mtime = mt;
            self.external_cfg_error = None;
            self.jsonc_error = None;
            self.version_history = load_version_history();
            self.jsonc_input
                .update(cx, |inp, cx| inp.set_text(good_text, cx));
            self.recompute_theme(window, cx);
            cx.notify();
        }
    }

    pub(super) fn mutate_config(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut KarasConfig),
    ) {
        let prev = self.cfg_raw.clone();
        f(&mut self.cfg);
        if let Ok((new_raw, mt)) = save_config_struct(&self.cfg, Some(&prev)) {
            self.cfg_raw = new_raw;
            self.cfg_mtime = mt;
            self.version_history = load_version_history();
        }
        self.recompute_theme(window, cx);
        if self.chat_pinned_bottom {
            // Blocks may unfold or text grow because of this; stay at the end while they do.
            self.chat_follow_until.set(Some(Instant::now() + REVEAL_CLOSE));
        }
        cx.notify();
    }

    /// Has the picture behind the window follow the settings and the appearance.
    pub(super) fn sync_background(&mut self, cx: &mut Context<Self>) {
        let dark = self.theme.dark;
        let source = self.cfg.window.image_for(dark).map(|image| Source::of(image, dark));
        if source == self.background.source {
            return;
        }
        self.background.source = source.clone();
        let Some(source) = source else {
            self.background = Background::default();
            return;
        };
        // The one before stays until this one is ready.
        cx.spawn(async move |this, cx| {
            let wanted = source.clone();
            let picture = cx.background_executor().spawn(async move { source.load() }).await;
            let _ = this.update(cx, |app, cx| {
                if app.background.source.as_ref() == Some(&wanted) {
                    app.background.missing = picture.is_none();
                    app.background.picture = picture.map(Arc::new);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn laid_background(&self) -> Option<Laid> {
        let picture = self.background.picture.clone()?;
        let place = Place::of(self.cfg.window.image_for(self.theme.dark)?, picture.fit);
        Some(Laid { picture, place })
    }

    /// Puts this picture behind the window, or asks for one.
    pub(super) fn pick_background(
        &mut self,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = path {
            let picked =
                BackgroundImage { path: path.to_string_lossy().into_owned(), ..Default::default() };
            let dark = self.theme.dark;
            return self.mutate_config(window, cx, |cfg| match cfg.window.image_for_mut(dark) {
                Some(image) => *image = picked,
                None => cfg.window.image = Some(picked),
            });
        }
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(self.lang, "Use as background", "用作背景").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update_in(cx, |app, window, cx| {
                if let Some(path) = paths.into_iter().next() {
                    app.pick_background(Some(path), window, cx);
                }
            });
        })
        .detach();
    }

    /// Moves the picture with the mouse, and saves where it was let go.
    pub(super) fn drag_background(&mut self, drag: Drag, window: &mut Window, cx: &mut Context<Self>) {
        match drag {
            Drag::Start(at) => {
                self.background_drag = self.laid_background().map(|laid| (at, laid.place));
            }
            Drag::Move { to, shrunk } => {
                let (Some((from, place)), Some(laid)) = (self.background_drag, self.laid_background())
                else {
                    return;
                };
                let by = (f32::from(to.x - from.x) / shrunk, f32::from(to.y - from.y) / shrunk);
                let whole = window.viewport_size();
                let whole = gpui::size(whole.width.into(), whole.height.into());
                let place = laid.picture.dragged(whole, place, by, window.scale_factor());
                if let Some(image) = self.cfg.window.image_for_mut(self.theme.dark) {
                    let part = |at: f32| Some((f64::from(at) * 1000.0).round() / 1000.0);
                    (image.x, image.y) = (part(place.x), part(place.y));
                }
            }
            Drag::End => {
                if self.background_drag.take().is_some() {
                    self.mutate_config(window, cx, |_| {});
                }
            }
        }
        cx.notify();
    }

    /// Says that the settings file has a mistake, and what can be done about it.
    pub(super) fn view_config_error(
        &self,
        wh: AnyWindowHandle,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (th, lang) = (self.theme, self.lang);
        let (e, acx) = (cx.entity(), cx.to_async());
        self.exits.config_error.shown().map(|(err, gone)| {
            let (e_rb, acx_rb) = (e.clone(), acx.clone());
            let (e_ed, acx_ed) = (e.clone(), acx.clone());
            let banner = div()
                .key("ext-cfg-error-banner")
                .absolute()
                .top(gpui::px(52.0))
                .right(gpui::px(16.0))
                .max_w(gpui::px(460.0))
                .p(gpui::px(12.0))
                .rounded(gpui::px(11.0))
                .bg(th.popover)
                .border_1()
                .border_color(crate::ui::theme::with_alpha(th.danger, 0.65))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap(gpui::px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(gpui::px(7.0))
                        .child(crate::ui::components::svg_icon(
                            "icons/shield-alert.svg",
                            14.5,
                            th.danger,
                        ))
                        .child(
                            div()
                                .text_size(gpui::px(12.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(th.danger)
                                .child(tr(
                                    lang,
                                    "settings.jsonc validation failed (previous config kept)",
                                    "settings.jsonc 校验失败（已保留上次有效配置）",
                                )),
                        ),
                )
                .child(
                    div()
                        .px(gpui::px(8.0))
                        .py(gpui::px(5.0))
                        .rounded(gpui::px(6.0))
                        .bg(crate::ui::theme::with_alpha(th.danger, 0.10))
                        .font_family(th.fonts.mono)
                        .text_size(gpui::px(11.0))
                        .text_color(th.fg)
                        .child(err.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(gpui::px(8.0))
                        .child(
                            div()
                                .key("ext-cfg-edit-btn")
                                .px(gpui::px(9.0))
                                .py(gpui::px(4.5))
                                .rounded(gpui::px(6.0))
                                .bg(th.muted)
                                .border_1()
                                .border_color(th.border)
                                .cursor(gpui::CursorStyle::PointingHand)
                                .text_size(gpui::px(11.5))
                                .text_color(th.fg)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| {
                                    defer_app(&acx_ed, &e_ed, |a, cx| {
                                        a.open_settings(SettingsPage::Config, cx);
                                    });
                                })
                                .child(tr(lang, "Edit JSONC", "编辑 JSONC")),
                        )
                        .child(
                            div()
                                .key("ext-cfg-rollback-btn")
                                .px(gpui::px(10.0))
                                .py(gpui::px(4.5))
                                .rounded(gpui::px(6.0))
                                .bg(th.primary)
                                .cursor(gpui::CursorStyle::PointingHand)
                                .text_size(gpui::px(11.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| {
                                    defer_win(&acx_rb, wh, &e_rb, |a, win, cx| {
                                        a.rollback_external_config_error(win, cx);
                                    });
                                })
                                .child(tr(lang, "↺ Rollback", "↺ 一键回滚")),
                        ),
                );
            come_and_go("ext-cfg-error", gone, 4.0, banner)
        })
    }
}
