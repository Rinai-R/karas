//! Minimalist Karas Settings Modal + Bot Editor Modal + New Session Launcher Modal.
//!
//! Strictly adheres to the Karas design principle:
//! - GUI Settings stays radically minimalist: Appearance, 7 authentic Themes, Window Material & Opacity,
//!   core typography/sidebar dimensions — advanced settings live cleanly in AI-editable `~/.config/karas/settings.jsonc`
//!   with live validation + 1-click Version History rollback.

use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Div, Entity, FontWeight, SharedString, div, hsla, prelude::*, px,
};
use karas_core::config::{KarasConfig, THEME_PRESETS, VersionRow};
use karas_core::i18n::{Lang, tr};
use karas_core::workspace::{BOT_COLORS, BOT_PRESETS, KarasBot};

use crate::components::{KarasTextInput, svg_icon};
use crate::sidebar::render_bot_avatar;
use crate::theme::{KarasTheme, hex_to_hsla, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Visual,
    Jsonc,
}

pub struct SettingsModalCallbacks {
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_switch_tab: Arc<dyn Fn(SettingsTab) + 'static>,
    pub on_set_appearance: Arc<dyn Fn(String) + 'static>,
    pub on_set_theme: Arc<dyn Fn(String) + 'static>,
    pub on_set_material: Arc<dyn Fn(String) + 'static>,
    pub on_step_opacity: Arc<dyn Fn(f64) + 'static>,
    pub on_step_ui_font: Arc<dyn Fn(i32) + 'static>,
    pub on_step_sidebar_w: Arc<dyn Fn(i32) + 'static>,
    pub on_step_term_font: Arc<dyn Fn(i32) + 'static>,
    pub on_step_term_lh: Arc<dyn Fn(f64) + 'static>,
    pub on_set_pane_gap: Arc<dyn Fn(u32) + 'static>,
    pub on_save_jsonc: Arc<dyn Fn() + 'static>,
    pub on_format_jsonc: Arc<dyn Fn() + 'static>,
    pub on_restore_version: Arc<dyn Fn(String) + 'static>,
}

pub struct SettingsModalProps<'a> {
    pub cfg: &'a KarasConfig,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub tab: SettingsTab,
    pub jsonc_input: Entity<KarasTextInput>,
    pub jsonc_error: Option<&'a str>,
    pub jsonc_saved_flash: bool,
    pub history: &'a [VersionRow],
    pub cb: SettingsModalCallbacks,
}

pub fn render_settings_modal(p: SettingsModalProps<'_>) -> gpui::Stateful<Div> {
    let th = p.theme;
    let lang = p.lang;
    let on_close_bg = p.cb.on_close.clone();
    let on_close_x = p.cb.on_close.clone();
    let on_tab_v = p.cb.on_switch_tab.clone();
    let on_tab_j = p.cb.on_switch_tab.clone();

    let tab_pill = |id: &'static str, label: &'static str, active: bool| {
        div()
            .id(id)
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.0))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .bg(if active {
                th.selected
            } else {
                hsla(0.0, 0.0, 0.0, 0.0)
            })
            .text_color(if active { th.fg } else { th.muted_fg })
            .hover(move |s| s.bg(th.hover).text_color(th.fg))
            .child(label)
    };

    let body: AnyElement = match p.tab {
        SettingsTab::Visual => render_visual_settings(&p).into_any_element(),
        SettingsTab::Jsonc => render_jsonc_settings(&p).into_any_element(),
    };

    div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.52))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_close_bg())
        .child(
            div()
                .id("settings-modal-card")
                .w(px(640.0))
                .max_h(px(680.0))
                .rounded(px(14.0))
                .bg(th.card)
                .border_1()
                .border_color(th.border)
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .h(px(50.0))
                        .px(px(18.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(th.divider)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(th.fg)
                                        .child(tr(lang, "Settings", "设置")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .p(px(3.0))
                                        .rounded(px(9.0))
                                        .bg(th.muted)
                                        .child(
                                            tab_pill(
                                                "set-tab-visual",
                                                tr(lang, "Appearance", "外观"),
                                                p.tab == SettingsTab::Visual,
                                            )
                                            .on_click(move |_, _, _| {
                                                on_tab_v(SettingsTab::Visual)
                                            }),
                                        )
                                        .child(
                                            tab_pill(
                                                "set-tab-jsonc",
                                                "settings.jsonc",
                                                p.tab == SettingsTab::Jsonc,
                                            )
                                            .on_click(move |_, _, _| on_tab_j(SettingsTab::Jsonc)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id("set-close-x")
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_close_x())
                                .child(svg_icon("icons/x.svg", 15.0, th.muted_fg)),
                        ),
                )
                .child(body),
        )
}

fn render_visual_settings(p: &SettingsModalProps<'_>) -> gpui::Stateful<Div> {
    let th = p.theme;
    let lang = p.lang;
    let cfg = p.cfg;

    // Appearance selector (system / light / dark).
    let mut app_pills = Vec::new();
    for (id, en, zh) in [
        ("system", "System", "跟随系统"),
        ("light", "Light", "浅色"),
        ("dark", "Dark", "深色"),
    ] {
        let active = cfg.appearance == id;
        let cb = p.cb.on_set_appearance.clone();
        let val = id.to_string();
        app_pills.push(
            div()
                .id(SharedString::from(format!("set-app-{id}")))
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(if active { th.primary } else { th.border })
                .bg(if active {
                    with_alpha(th.primary, 0.16)
                } else {
                    th.muted
                })
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { th.fg } else { th.muted_fg })
                .hover(move |s| s.bg(th.hover).text_color(th.fg))
                .on_click(move |_, _, _| cb(val.clone()))
                .child(tr(lang, en, zh))
                .into_any_element(),
        );
    }

    // 7 Authentic Karas Theme swatches.
    let mut theme_cards = Vec::new();
    for preset in THEME_PRESETS {
        let active = cfg.theme == preset.id;
        let cb = p.cb.on_set_theme.clone();
        let id = preset.id.to_string();
        let preview_bg = hex_to_hsla(preset.background);
        let swatch_dots: Vec<AnyElement> = preset
            .swatches
            .iter()
            .map(|hex| {
                div()
                    .size(px(9.0))
                    .rounded_full()
                    .bg(hex_to_hsla(hex))
                    .into_any_element()
            })
            .collect();
        theme_cards.push(
            div()
                .id(SharedString::from(format!("set-theme-{}", preset.id)))
                .w(px(138.0))
                .p(px(9.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(if active { th.primary } else { th.border })
                .bg(if active {
                    with_alpha(th.primary, 0.13)
                } else {
                    th.muted
                })
                .cursor(CursorStyle::PointingHand)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| cb(id.clone()))
                .child(
                    div()
                        .h(px(22.0))
                        .w_full()
                        .rounded(px(5.0))
                        .bg(preview_bg)
                        .border_1()
                        .border_color(with_alpha(th.border, 0.6))
                        .px(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .children(swatch_dots),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(th.fg)
                        .child(preset.name),
                )
                .into_any_element(),
        );
    }

    // Window Material selector (none / sidebar / frosted / glass / glass-clear).
    let mut mat_pills = Vec::new();
    for (id, en, zh) in [
        ("none", "Opaque", "实色"),
        ("sidebar", "Sidebar", "侧栏毛玻璃"),
        ("frosted", "Frosted", "全窗磨砂"),
        ("glass", "Liquid Glass", "液态玻璃"),
        ("glass-clear", "Clear Glass", "通透玻璃"),
    ] {
        let active = cfg.window.material == id;
        let cb = p.cb.on_set_material.clone();
        let val = id.to_string();
        mat_pills.push(
            div()
                .id(SharedString::from(format!("set-mat-{id}")))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(if active { th.primary } else { th.border })
                .bg(if active {
                    with_alpha(th.primary, 0.16)
                } else {
                    th.muted
                })
                .cursor(CursorStyle::PointingHand)
                .text_size(px(11.5))
                .text_color(if active { th.fg } else { th.muted_fg })
                .hover(move |s| s.bg(th.hover).text_color(th.fg))
                .on_click(move |_, _, _| cb(val.clone()))
                .child(tr(lang, en, zh))
                .into_any_element(),
        );
    }

    let stepper = |id_prefix: &'static str,
                   label: &'static str,
                   val_str: String,
                   on_dec: Arc<dyn Fn() + 'static>,
                   on_inc: Arc<dyn Fn() + 'static>| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .py(px(6.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(th.fg)
                    .child(label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-dec")))
                            .size(px(24.0))
                            .rounded(px(6.0))
                            .bg(th.muted)
                            .border_1()
                            .border_color(th.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(13.0))
                            .text_color(th.fg)
                            .hover(move |s| s.bg(th.hover))
                            .on_click(move |_, _, _| on_dec())
                            .child("−"),
                    )
                    .child(
                        div()
                            .w(px(58.0))
                            .text_center()
                            .text_size(px(12.0))
                            .font_family("JetBrainsMono Nerd Font Mono")
                            .text_color(th.fg)
                            .child(val_str),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-inc")))
                            .size(px(24.0))
                            .rounded(px(6.0))
                            .bg(th.muted)
                            .border_1()
                            .border_color(th.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(13.0))
                            .text_color(th.fg)
                            .hover(move |s| s.bg(th.hover))
                            .on_click(move |_, _, _| on_inc())
                            .child("+"),
                    ),
            )
    };

    let op_dec = {
        let cb = p.cb.on_step_opacity.clone();
        Arc::new(move || cb(-0.05))
    };
    let op_inc = {
        let cb = p.cb.on_step_opacity.clone();
        Arc::new(move || cb(0.05))
    };
    let ui_dec = {
        let cb = p.cb.on_step_ui_font.clone();
        Arc::new(move || cb(-1))
    };
    let ui_inc = {
        let cb = p.cb.on_step_ui_font.clone();
        Arc::new(move || cb(1))
    };
    let sb_dec = {
        let cb = p.cb.on_step_sidebar_w.clone();
        Arc::new(move || cb(-16))
    };
    let sb_inc = {
        let cb = p.cb.on_step_sidebar_w.clone();
        Arc::new(move || cb(16))
    };
    let tf_dec = {
        let cb = p.cb.on_step_term_font.clone();
        Arc::new(move || cb(-1))
    };
    let tf_inc = {
        let cb = p.cb.on_step_term_font.clone();
        Arc::new(move || cb(1))
    };
    let tl_dec = {
        let cb = p.cb.on_step_term_lh.clone();
        Arc::new(move || cb(-0.05))
    };
    let tl_inc = {
        let cb = p.cb.on_step_term_lh.clone();
        Arc::new(move || cb(0.05))
    };

    let mut gap_pills = Vec::new();
    for g in [0u32, 4, 8, 12] {
        let active = cfg.pane_gap == g;
        let cb = p.cb.on_set_pane_gap.clone();
        gap_pills.push(
            div()
                .id(SharedString::from(format!("set-gap-{g}")))
                .px(px(9.0))
                .py(px(3.5))
                .rounded(px(6.0))
                .border_1()
                .border_color(if active { th.primary } else { th.border })
                .bg(if active {
                    with_alpha(th.primary, 0.16)
                } else {
                    th.muted
                })
                .cursor(CursorStyle::PointingHand)
                .text_size(px(11.5))
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_color(if active { th.fg } else { th.muted_fg })
                .on_click(move |_, _, _| cb(g))
                .child(format!("{g}px"))
                .into_any_element(),
        );
    }

    div()
        .id("set-visual-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.muted_fg)
                        .child(tr(lang, "APPEARANCE", "外观模式")),
                )
                .child(div().flex().gap(px(8.0)).children(app_pills)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.muted_fg)
                        .child(tr(lang, "THEME", "主题色板")),
                )
                .child(div().flex().flex_wrap().gap(px(8.0)).children(theme_cards)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.muted_fg)
                        .child(tr(lang, "WINDOW MATERIAL", "窗口材质")),
                )
                .child(div().flex().flex_wrap().gap(px(6.0)).children(mat_pills)),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(10.0))
                .bg(with_alpha(th.muted, 0.7))
                .border_1()
                .border_color(th.divider)
                .flex()
                .flex_col()
                .child(stepper(
                    "set-op",
                    tr(lang, "Window Opacity", "窗口透明度"),
                    format!("{:.0}%", cfg.window.opacity * 100.0),
                    op_dec,
                    op_inc,
                ))
                .child(stepper(
                    "set-uif",
                    tr(lang, "UI Font Size", "界面字号"),
                    format!("{}px", cfg.ui.font_size),
                    ui_dec,
                    ui_inc,
                ))
                .child(stepper(
                    "set-sbw",
                    tr(lang, "Sidebar Width", "侧栏宽度"),
                    format!("{}px", cfg.sidebar.width),
                    sb_dec,
                    sb_inc,
                ))
                .child(stepper(
                    "set-tf",
                    tr(lang, "Terminal Font Size", "终端字号"),
                    format!("{}px", cfg.terminal.font_size),
                    tf_dec,
                    tf_inc,
                ))
                .child(stepper(
                    "set-tlh",
                    tr(lang, "Terminal Line Height", "终端行高"),
                    format!("{:.2}", cfg.terminal.line_height),
                    tl_dec,
                    tl_inc,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pt(px(8.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(th.fg)
                                .child(tr(lang, "Pane Gap", "面板间距")),
                        )
                        .child(div().flex().gap(px(6.0)).children(gap_pills)),
                ),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .child(tr(
                    lang,
                    "Advanced options live in ~/.config/karas/settings.jsonc and hot-reload automatically when edited by you or your AI agents.",
                    "高级样式与参数收口在 ~/.config/karas/settings.jsonc，支持外部或 AI 直接编辑并在 0.5s 内自动热重载。",
                )),
        )
}

fn render_jsonc_settings(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let on_save = p.cb.on_save_jsonc.clone();
    let on_fmt = p.cb.on_format_jsonc.clone();

    let mut history_rows = Vec::new();
    for (idx, row) in p.history.iter().take(6).enumerate() {
        let text_clone = row.text.clone();
        let cb = p.cb.on_restore_version.clone();
        let ts = chrono::DateTime::from_timestamp_millis(row.at)
            .map(|dt| {
                dt.with_timezone(&chrono::Local)
                    .format("%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_else(|| format!("#{}", idx + 1));
        history_rows.push(
            div()
                .id(SharedString::from(format!("set-hist-{idx}")))
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(th.muted)
                .border_1()
                .border_color(th.border)
                .cursor(CursorStyle::PointingHand)
                .text_size(px(11.0))
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_color(th.muted_fg)
                .hover(move |s| s.bg(th.hover).text_color(th.fg))
                .on_click(move |_, _, _| cb(text_clone.clone()))
                .child(format!("↺ {ts}"))
                .into_any_element(),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_family("JetBrainsMono Nerd Font Mono")
                        .text_color(th.muted_fg)
                        .child("~/.config/karas/settings.jsonc"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("set-jsonc-fmt")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(th.muted)
                                .border_1()
                                .border_color(th.border)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(11.5))
                                .text_color(th.fg)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_fmt())
                                .child(tr(lang, "Format", "格式化")),
                        )
                        .child(
                            div()
                                .id("set-jsonc-save")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| on_save())
                                .child(if p.jsonc_saved_flash {
                                    tr(lang, "Saved ✓", "已保存 ✓")
                                } else {
                                    tr(lang, "Save & Apply", "保存并应用")
                                }),
                        ),
                ),
        )
        .when_some(p.jsonc_error, |d, err| {
            d.child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .bg(with_alpha(th.danger, 0.14))
                    .border_1()
                    .border_color(with_alpha(th.danger, 0.45))
                    .text_size(px(11.5))
                    .text_color(th.danger)
                    .child(err.to_string()),
            )
        })
        .child(
            div()
                .id("set-jsonc-scroll")
                .flex_1()
                .min_h(px(260.0))
                .max_h(px(340.0))
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(th.code_bg)
                .border_1()
                .border_color(th.border)
                .overflow_y_scroll()
                .child(p.jsonc_input.clone()),
        )
        .when(!history_rows.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(th.muted_fg)
                            .child(tr(lang, "VERSION HISTORY (1-CLICK ROLLBACK)", "版本历史（一键回滚）")),
                    )
                    .child(div().flex().flex_wrap().gap(px(6.0)).children(history_rows)),
            )
        })
}

// =========================================================================
// Bot Editor Modal (Create / Edit / Delete Bot with 192x192 Avatar Upload)
// =========================================================================

pub struct BotEditorProps<'a> {
    pub draft: &'a KarasBot,
    pub is_new: bool,
    pub name_input: Entity<KarasTextInput>,
    pub prompt_input: Entity<KarasTextInput>,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_pick_avatar: Arc<dyn Fn() + 'static>,
    pub on_clear_avatar: Arc<dyn Fn() + 'static>,
    pub on_set_preset: Arc<dyn Fn(String) + 'static>,
    pub on_set_color: Arc<dyn Fn(String) + 'static>,
    pub on_save: Arc<dyn Fn() + 'static>,
    pub on_delete: Option<Arc<dyn Fn() + 'static>>,
}

pub fn render_bot_editor_modal(p: BotEditorProps<'_>) -> gpui::Stateful<Div> {
    let th = p.theme;
    let lang = p.lang;
    let on_close_bg = p.on_close.clone();
    let on_close_x = p.on_close.clone();
    let on_pick = p.on_pick_avatar.clone();
    let on_clear = p.on_clear_avatar.clone();
    let on_save = p.on_save.clone();

    let preset_pills: Vec<AnyElement> = BOT_PRESETS
        .iter()
        .map(|(emoji, _name, _prompt)| {
            let active = p.draft.image == *emoji || p.draft.mascot == *emoji;
            let cb = p.on_set_preset.clone();
            let em = (*emoji).to_string();
            div()
                .id(SharedString::from(format!("bot-pre-{emoji}")))
                .size(px(32.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(if active { th.primary } else { th.border })
                .bg(if active {
                    with_alpha(th.primary, 0.16)
                } else {
                    th.muted
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .text_size(px(16.0))
                .on_click(move |_, _, _| cb(em.clone()))
                .child(*emoji)
                .into_any_element()
        })
        .collect();

    let color_dots: Vec<AnyElement> = BOT_COLORS
        .iter()
        .map(|hex| {
            let active = p.draft.color == *hex;
            let cb = p.on_set_color.clone();
            let h = (*hex).to_string();
            div()
                .id(SharedString::from(format!("bot-col-{hex}")))
                .size(px(22.0))
                .rounded_full()
                .bg(hex_to_hsla(hex))
                .border_2()
                .border_color(if active { th.fg } else { hsla(0.0, 0.0, 0.0, 0.0) })
                .cursor(CursorStyle::PointingHand)
                .on_click(move |_, _, _| cb(h.clone()))
                .into_any_element()
        })
        .collect();

    div()
        .id("bot-modal-bg")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.52))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_close_bg())
        .child(
            div()
                .id("bot-modal-card")
                .w(px(480.0))
                .rounded(px(14.0))
                .bg(th.card)
                .border_1()
                .border_color(th.border)
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.fg)
                                .child(if p.is_new {
                                    tr(lang, "New Bot", "新建机器人")
                                } else {
                                    tr(lang, "Edit Bot", "编辑机器人")
                                }),
                        )
                        .child(
                            div()
                                .id("bot-close-x")
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_close_x())
                                .child(svg_icon("icons/x.svg", 14.0, th.muted_fg)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .child(render_bot_avatar(p.draft, 52.0, th))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("bot-upload-avatar")
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(7.0))
                                                .bg(th.muted)
                                                .border_1()
                                                .border_color(th.border)
                                                .cursor(CursorStyle::PointingHand)
                                                .text_size(px(12.0))
                                                .text_color(th.fg)
                                                .hover(move |s| s.bg(th.hover))
                                                .on_click(move |_, _, _| on_pick())
                                                .child(tr(lang, "Upload Avatar...", "上传头像…")),
                                        )
                                        .when(!p.draft.avatar.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .id("bot-clear-avatar")
                                                    .px(px(9.0))
                                                    .py(px(5.0))
                                                    .rounded(px(7.0))
                                                    .cursor(CursorStyle::PointingHand)
                                                    .text_size(px(12.0))
                                                    .text_color(th.muted_fg)
                                                    .hover(move |s| s.bg(th.hover))
                                                    .on_click(move |_, _, _| on_clear())
                                                    .child(tr(lang, "Reset", "重置")),
                                            )
                                        }),
                                )
                                .child(div().flex().gap(px(6.0)).children(color_dots)),
                        ),
                )
                .child(div().flex().gap(px(6.0)).children(preset_pills))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(th.muted_fg)
                                .child(tr(lang, "Name", "名称")),
                        )
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(th.muted)
                                .border_1()
                                .border_color(th.border)
                                .child(p.name_input.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(th.muted_fg)
                                .child(tr(lang, "System Prompt", "默认系统提示词")),
                        )
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .min_h(px(76.0))
                                .rounded(px(8.0))
                                .bg(th.muted)
                                .border_1()
                                .border_color(th.border)
                                .child(p.prompt_input.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pt(px(4.0))
                        .child(if let Some(del) = p.on_delete {
                            div()
                                .id("bot-del-btn")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.0))
                                .text_color(th.danger)
                                .hover(move |s| s.bg(with_alpha(th.danger, 0.14)))
                                .on_click(move |_, _, _| del())
                                .child(tr(lang, "Delete Bot", "删除机器人"))
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            div()
                                .id("bot-save-btn")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| on_save())
                                .child(tr(lang, "Save Bot", "保存")),
                        ),
                ),
        )
}

// =========================================================================
// New Session Launcher Modal
// =========================================================================

pub struct NewChatModalProps<'a> {
    pub cwd_input: Entity<KarasTextInput>,
    pub selected_agent: &'a str,
    pub installed_agents: &'a [String],
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_pick_agent: Arc<dyn Fn(String) + 'static>,
    pub on_launch: Arc<dyn Fn() + 'static>,
}

pub fn render_new_chat_modal(p: NewChatModalProps<'_>) -> gpui::Stateful<Div> {
    let th = p.theme;
    let lang = p.lang;
    let on_close_bg = p.on_close.clone();
    let on_close_x = p.on_close.clone();
    let on_launch = p.on_launch.clone();

    let defaults = ["omp", "claude", "codex", "pi", "grok", "shell"];
    let mut agents: Vec<String> = if p.installed_agents.is_empty() {
        defaults.iter().map(|s| (*s).to_string()).collect()
    } else {
        let mut v = p.installed_agents.to_vec();
        if !v.iter().any(|a| a == "shell") {
            v.push("shell".to_string());
        }
        v
    };
    agents.dedup();

    let agent_cards: Vec<AnyElement> = agents
        .into_iter()
        .map(|ag| {
            let active = p.selected_agent == ag;
            let cb = p.on_pick_agent.clone();
            let ag_click = ag.clone();
            div()
                .id(SharedString::from(format!("new-ag-{ag}")))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(if active { th.primary } else { th.border })
                .bg(if active {
                    with_alpha(th.primary, 0.16)
                } else {
                    th.muted
                })
                .flex()
                .items_center()
                .gap(px(7.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| cb(ag_click.clone()))
                .child(crate::sidebar::render_agent_mark(&ag, active, 15.0, th))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(th.fg)
                        .child(ag),
                )
                .into_any_element()
        })
        .collect();

    div()
        .id("new-chat-bg")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.52))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_close_bg())
        .child(
            div()
                .id("new-chat-card")
                .w(px(460.0))
                .rounded(px(14.0))
                .bg(th.card)
                .border_1()
                .border_color(th.border)
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.fg)
                                .child(tr(lang, "New Session", "新建会话")),
                        )
                        .child(
                            div()
                                .id("new-chat-x")
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_close_x())
                                .child(svg_icon("icons/x.svg", 14.0, th.muted_fg)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(th.muted_fg)
                                .child(tr(lang, "Agent", "选择 Agent")),
                        )
                        .child(div().flex().flex_wrap().gap(px(8.0)).children(agent_cards)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(th.muted_fg)
                                .child(tr(lang, "Working Directory", "工作目录")),
                        )
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(th.muted)
                                .border_1()
                                .border_color(th.border)
                                .child(p.cwd_input.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .child(
                            div()
                                .id("new-chat-launch-btn")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(move |_, _, _| on_launch())
                                .child(tr(lang, "Launch in herdr-core", "启动会话")),
                        ),
                ),
        )
}
