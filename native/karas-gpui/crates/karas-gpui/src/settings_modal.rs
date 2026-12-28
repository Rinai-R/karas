//! Minimalist Karas Settings Modal (1:1 GPUI port of `karas_settings.go`)
//! + Bot Editor Modal + New Session Launcher Modal.
//!
//! Serene grouped-card hierarchy with spring-animated width transitions and
//! directional slide page entrances:
//! - Home: Appearance, Theme (5-color swatch), Language; Window & Layout,
//!   Dictation, Keyboard shortcuts; Edit `settings.jsonc`; quiet About footer.
//! - Sub-pages: Theme (7 presets), Layout (2 grouped cards), Dictation,
//!   Shortcuts, Config (`settings.jsonc` at 660px with collapsible Version
//!   History), About.

use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Div, Entity, FontWeight, SharedString, div, hsla, prelude::*, px,
};
use karas_core::config::{KarasConfig, THEME_PRESETS, ThemePreset, VersionRow};
use karas_core::i18n::{Lang, tr};
use karas_core::workspace::{BOT_COLORS, BOT_PRESETS, KarasBot};

use crate::components::{KarasTextInput, svg_icon};
use crate::motion::{modal_backdrop_fade, modal_card_glide, slide_page_entrance, spring_width};
use crate::sidebar::render_bot_avatar;
use crate::theme::{KarasTheme, hex_to_hsla, with_alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Home,
    Theme,
    Layout,
    Dictation,
    Shortcuts,
    Config,
    About,
}

pub struct SettingsModalCallbacks {
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_navigate: Arc<dyn Fn(SettingsPage, f32) + 'static>, // dir: +1.0 forward, -1.0 back
    pub on_set_appearance: Arc<dyn Fn(String) + 'static>,
    pub on_set_theme: Arc<dyn Fn(String) + 'static>,
    pub on_set_lang: Arc<dyn Fn(Lang) + 'static>,
    pub on_set_material: Arc<dyn Fn(String) + 'static>,
    pub on_step_opacity: Arc<dyn Fn(f64) + 'static>,
    pub on_step_ui_font: Arc<dyn Fn(i32) + 'static>,
    pub on_step_sidebar_w: Arc<dyn Fn(i32) + 'static>,
    pub on_step_term_font: Arc<dyn Fn(i32) + 'static>,
    pub on_step_term_lh: Arc<dyn Fn(f64) + 'static>,
    pub on_step_term_weight: Arc<dyn Fn(i32) + 'static>,
    pub on_set_pane_gap: Arc<dyn Fn(u32) + 'static>,
    pub on_toggle_voice: Arc<dyn Fn() + 'static>,
    pub on_set_voice_mode: Arc<dyn Fn(String) + 'static>,
    pub on_set_voice_lang: Arc<dyn Fn(String) + 'static>,
    pub on_toggle_versions: Arc<dyn Fn() + 'static>,
    pub on_save_jsonc: Arc<dyn Fn() + 'static>,
    pub on_format_jsonc: Arc<dyn Fn() + 'static>,
    pub on_restore_defaults: Arc<dyn Fn() + 'static>,
    pub on_restore_version: Arc<dyn Fn(String) + 'static>,
}

pub struct SettingsModalProps<'a> {
    pub cfg: &'a KarasConfig,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub page: SettingsPage,
    pub page_seq: u64,
    pub page_dir: f32,
    pub versions_open: bool,
    pub jsonc_input: Entity<KarasTextInput>,
    pub jsonc_error: Option<&'a str>,
    pub jsonc_saved_flash: bool,
    pub history: &'a [VersionRow],
    pub cb: SettingsModalCallbacks,
}

fn page_title(page: SettingsPage, lang: Lang) -> &'static str {
    match page {
        SettingsPage::Home => tr(lang, "Settings", "设置"),
        SettingsPage::Theme => tr(lang, "Theme", "主题"),
        SettingsPage::Layout => tr(lang, "Window & Layout", "窗口与排版"),
        SettingsPage::Dictation => tr(lang, "Dictation", "语音听写"),
        SettingsPage::Shortcuts => tr(lang, "Keyboard shortcuts", "快捷键"),
        SettingsPage::Config => "settings.jsonc",
        SettingsPage::About => tr(lang, "About Karas", "关于 Karas"),
    }
}

fn theme_preset_for(id: &str, light: bool) -> &'static ThemePreset {
    if light {
        return THEME_PRESETS.last().unwrap_or(&THEME_PRESETS[0]);
    }
    THEME_PRESETS
        .iter()
        .find(|pr| pr.id == id)
        .unwrap_or(&THEME_PRESETS[0])
}

fn material_label(lang: Lang, material: &str) -> &'static str {
    match material {
        "sidebar" => tr(lang, "Sidebar", "侧栏毛玻璃"),
        "frosted" => tr(lang, "Frosted", "全窗磨砂"),
        "glass" => tr(lang, "Glass", "液态玻璃"),
        "glass-clear" => tr(lang, "Clear", "通透玻璃"),
        _ => tr(lang, "Opaque", "实色"),
    }
}

fn settings_group(th: KarasTheme) -> Div {
    div()
        .w_full()
        .rounded(px(10.0))
        .bg(th.card)
        .border_1()
        .border_color(with_alpha(th.border, 0.65))
        .flex()
        .flex_col()
        .overflow_hidden()
}

fn row_sep(th: KarasTheme) -> Div {
    div()
        .w_full()
        .h(px(1.0))
        .bg(with_alpha(th.border, 0.45))
}

fn kbd_badge(th: KarasTheme, keys: &'static str) -> Div {
    div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(th.muted)
        .border_1()
        .border_color(with_alpha(th.border, 0.7))
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.muted_fg)
        .child(keys)
}

fn swatch_strip(th: KarasTheme, preset: &ThemePreset) -> Div {
    let swatches: Vec<AnyElement> = preset
        .swatches
        .iter()
        .map(|hex| {
            div()
                .w(px(6.0))
                .h(px(10.0))
                .rounded(px(2.0))
                .bg(hex_to_hsla(hex))
                .into_any_element()
        })
        .collect();

    div()
        .py(px(3.0))
        .px(px(4.0))
        .rounded(px(5.0))
        .bg(hex_to_hsla(preset.background))
        .border_1()
        .border_color(with_alpha(th.border, 0.7))
        .flex()
        .items_center()
        .gap(px(2.5))
        .children(swatches)
}

fn segmented_control<T: Clone + PartialEq + 'static>(
    id_prefix: &'static str,
    th: KarasTheme,
    items: Vec<(T, &'static str)>,
    current: &T,
    full_width: bool,
    mono: bool,
    on_pick: Arc<dyn Fn(T) + 'static>,
) -> Div {
    let track_bg = if th.dark {
        with_alpha(th.canvas_bg, 0.72)
    } else {
        th.muted
    };
    let thumb_bg = if th.dark { th.selected } else { th.card };
    let thumb_border = with_alpha(th.border, if th.dark { 0.85 } else { 0.9 });

    let pills: Vec<AnyElement> = items
        .into_iter()
        .enumerate()
        .map(|(idx, (val, label))| {
            let active = &val == current;
            let cb = on_pick.clone();
            let pick_val = val.clone();
            div()
                .id(SharedString::from(format!("{id_prefix}-{idx}")))
                .when(full_width, |d| {
                    d.flex_1().flex().items_center().justify_center()
                })
                .px(px(if full_width { 6.0 } else { 9.0 }))
                .py(px(3.5))
                .rounded(px(5.5))
                .border_1()
                .border_color(if active {
                    thumb_border
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                })
                .bg(if active {
                    thumb_bg
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                })
                .cursor(CursorStyle::PointingHand)
                .text_size(px(if mono { 11.5 } else { 12.0 }))
                .when(mono, |d| d.font_family("JetBrainsMono Nerd Font Mono"))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { th.fg } else { th.muted_fg })
                .when(!active, |d| d.hover(move |s| s.text_color(th.fg)))
                .on_click(move |_, _, _| {
                    if !active {
                        cb(pick_val.clone());
                    }
                })
                .child(label)
                .into_any_element()
        })
        .collect();

    div()
        .when(full_width, |d| d.w_full())
        .p(px(2.0))
        .rounded(px(7.5))
        .bg(track_bg)
        .border_1()
        .border_color(with_alpha(th.border, 0.55))
        .flex()
        .items_center()
        .gap(px(2.0))
        .children(pills)
}

fn nav_row(
    id: &'static str,
    th: KarasTheme,
    label: &'static str,
    detail: impl IntoElement,
    on_click: Arc<dyn Fn() + 'static>,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(42.0))
        .py(px(8.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(with_alpha(th.muted, 0.5)))
        .on_click(move |_, _, _| on_click())
        .child(
            div()
                .flex_1()
                .text_size(px(13.0))
                .text_color(th.fg)
                .child(label),
        )
        .child(detail)
        .child(svg_icon("icons/chevron-right.svg", 12.0, th.muted_fg))
}

fn pill_btn(
    id: impl Into<SharedString>,
    th: KarasTheme,
    label: &'static str,
    active: bool,
    on_click: Arc<dyn Fn() + 'static>,
) -> gpui::Stateful<Div> {
    let id: SharedString = id.into();
    div()
        .id(id)
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .bg(if active { th.selected } else { th.muted })
        .border_1()
        .border_color(if active {
            with_alpha(th.primary, 0.45)
        } else {
            with_alpha(th.border, 0.65)
        })
        .cursor(CursorStyle::PointingHand)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { th.fg } else { th.muted_fg })
        .hover(move |s| s.bg(th.hover).text_color(th.fg))
        .on_click(move |_, _, _| on_click())
        .child(label)
}

fn stepper_row(
    id_prefix: &'static str,
    th: KarasTheme,
    label: &'static str,
    val_str: String,
    on_dec: Arc<dyn Fn() + 'static>,
    on_inc: Arc<dyn Fn() + 'static>,
) -> Div {
    div()
        .w_full()
        .min_h(px(42.0))
        .py(px(8.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(div().text_size(px(13.0)).text_color(th.fg).child(label))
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
                        .border_color(with_alpha(th.border, 0.7))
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
                        .w(px(54.0))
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
                        .border_color(with_alpha(th.border, 0.7))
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
}

pub fn render_settings_modal(p: SettingsModalProps<'_>) -> AnyElement {
    let th = p.theme;
    let lang = p.lang;
    let on_close_bg = p.cb.on_close.clone();
    let on_close_x = p.cb.on_close.clone();
    let on_back = p.cb.on_navigate.clone();

    let target_w = if p.page == SettingsPage::Config {
        660.0
    } else {
        494.0
    };

    let page_content: Div = match p.page {
        SettingsPage::Home => render_home_page(&p),
        SettingsPage::Theme => render_theme_page(&p),
        SettingsPage::Layout => render_layout_page(&p),
        SettingsPage::Dictation => render_dictation_page(&p),
        SettingsPage::Shortcuts => render_shortcuts_page(&p),
        SettingsPage::Config => render_config_page(&p),
        SettingsPage::About => render_about_page(&p),
    };

    let animated_page = slide_page_entrance(
        SharedString::from(format!("settings-page-{}", p.page_seq)),
        p.page_dir,
        page_content,
    );

    let header = div()
        .w_full()
        .h(px(46.0))
        .flex_shrink_0()
        .pl(px(14.0))
        .pr(px(12.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .border_b_1()
        .border_color(with_alpha(th.border, 0.6))
        .when(p.page != SettingsPage::Home, |d| {
            let nav = on_back.clone();
            d.child(
                div()
                    .id("settings-back-btn")
                    .size(px(28.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| nav(SettingsPage::Home, -1.0))
                    .child(svg_icon("icons/chevron-left.svg", 15.0, th.muted_fg)),
            )
        })
        .child(
            div()
                .flex_1()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(page_title(p.page, lang)),
        )
        .child(
            div()
                .id("settings-close-btn")
                .size(px(28.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .on_click(move |_, _, _| on_close_x())
                .child(svg_icon("icons/x.svg", 14.5, th.muted_fg)),
        );

    let card = div()
        .id("settings-modal-card")
        .max_h(px(640.0))
        .rounded(px(14.0))
        .bg(th.popover)
        .border_1()
        .border_color(th.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(header)
        .child(
            div()
                .id("settings-body-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(animated_page),
        );

    let animated_card = modal_card_glide(
        "settings-card-glide",
        div().child(spring_width("settings-card-w", target_w, Some(494.0), card)),
    );

    let backdrop = div()
        .id("settings-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.50))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_close_bg())
        .child(animated_card);

    modal_backdrop_fade("settings-backdrop-fade", backdrop)
}

fn page_container() -> Div {
    div()
        .w_full()
        .pt(px(14.0))
        .pb(px(16.0))
        .px(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
}

fn render_home_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let cfg = p.cfg;

    let cur_preset = theme_preset_for(&cfg.theme, cfg.appearance == "light" || !th.dark);

    let nav_theme = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Theme, 1.0))
    };
    let nav_layout = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Layout, 1.0))
    };
    let nav_dictation = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Dictation, 1.0))
    };
    let nav_shortcuts = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Shortcuts, 1.0))
    };
    let nav_config = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Config, 1.0))
    };
    let nav_about = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::About, 1.0))
    };

    // Group 1: Appearance, Theme, Language
    let group1 = settings_group(th)
        .child(
            div()
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(tr(lang, "Appearance", "外观")),
                )
                .child(segmented_control(
                    "set-app",
                    th,
                    vec![
                        ("system".to_string(), tr(lang, "System", "跟随系统")),
                        ("light".to_string(), tr(lang, "Light", "浅色")),
                        ("dark".to_string(), tr(lang, "Dark", "深色")),
                    ],
                    &cfg.appearance,
                    false,
                    false,
                    p.cb.on_set_appearance.clone(),
                )),
        )
        .child(row_sep(th))
        .child(nav_row(
            "set-nav-theme",
            th,
            tr(lang, "Theme", "主题"),
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(swatch_strip(th, cur_preset))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(th.muted_fg)
                        .child(cur_preset.name),
                ),
            nav_theme,
        ))
        .child(row_sep(th))
        .child(
            div()
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(tr(lang, "Language", "语言")),
                )
                .child(segmented_control(
                    "set-lang",
                    th,
                    vec![(Lang::Zh, "简体中文"), (Lang::En, "English")],
                    &lang,
                    false,
                    false,
                    p.cb.on_set_lang.clone(),
                )),
        );

    // Group 2: Window & Layout, Dictation, Keyboard shortcuts
    let layout_summary = format!(
        "{} · {}px",
        material_label(lang, &cfg.window.material),
        cfg.pane_gap
    );
    let voice_detail = if !cfg.voice.enabled {
        tr(lang, "Off", "已关闭")
    } else if cfg.voice.mode == "hold" {
        tr(lang, "Hold to talk", "按住说话")
    } else {
        tr(lang, "Tap to talk", "点击切换")
    };

    let group2 = settings_group(th)
        .child(nav_row(
            "set-nav-layout",
            th,
            tr(lang, "Window & Layout", "窗口与排版"),
            div()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(layout_summary),
            nav_layout,
        ))
        .child(row_sep(th))
        .child(nav_row(
            "set-nav-dictation",
            th,
            tr(lang, "Dictation", "语音听写"),
            div()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(voice_detail),
            nav_dictation,
        ))
        .child(row_sep(th))
        .child(nav_row(
            "set-nav-shortcuts",
            th,
            tr(lang, "Keyboard shortcuts", "快捷键"),
            kbd_badge(th, "⌘/"),
            nav_shortcuts,
        ));

    // Group 3: Edit configuration (settings.jsonc)
    let group3 = settings_group(th).child(
        div()
            .id("set-nav-config")
            .w_full()
            .py(px(10.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(with_alpha(th.muted, 0.5)))
            .on_click(move |_, _, _| nav_config())
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(th.fg)
                            .child(tr(lang, "Edit configuration", "编辑配置文件")),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_family("JetBrainsMono Nerd Font Mono")
                            .text_color(th.muted_fg)
                            .child("~/.config/karas/settings.jsonc"),
                    ),
            )
            .child(kbd_badge(th, "⇧⌘,"))
            .child(svg_icon("icons/chevron-right.svg", 12.0, th.muted_fg)),
    );

    // Quiet footer: Karas · Native GPUI + About >
    let footer = div()
        .w_full()
        .pt(px(4.0))
        .px(px(4.0))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .child("Karas · Native GPUI"),
        )
        .child(
            div()
                .id("set-nav-about")
                .py(px(3.0))
                .px(px(6.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(with_alpha(th.muted, 0.5)))
                .on_click(move |_, _, _| nav_about())
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(th.muted_fg)
                        .child(tr(lang, "About", "关于")),
                )
                .child(svg_icon("icons/chevron-right.svg", 11.0, th.muted_fg)),
        );

    page_container()
        .child(group1)
        .child(group2)
        .child(group3)
        .child(footer)
}

fn render_theme_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let active_id = theme_preset_for(&p.cfg.theme, p.cfg.appearance == "light" || !th.dark).id;

    let mut group = settings_group(th);
    for (idx, preset) in THEME_PRESETS.iter().enumerate() {
        if idx > 0 {
            group = group.child(row_sep(th));
        }
        let selected = preset.id == active_id;
        let cb = p.cb.on_set_theme.clone();
        let id = preset.id.to_string();
        let mode_lbl = if preset.light {
            tr(lang, "Light", "浅色")
        } else {
            tr(lang, "Dark", "深色")
        };

        group = group.child(
            div()
                .id(SharedString::from(format!("set-theme-{}", preset.id)))
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(with_alpha(th.muted, 0.5)))
                .on_click(move |_, _, _| cb(id.clone()))
                .child(swatch_strip(th, preset))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .child(preset.name),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(th.muted_fg)
                        .child(mode_lbl),
                )
                .child(if selected {
                    svg_icon("icons/check.svg", 14.0, th.fg).into_any_element()
                } else {
                    div().size(px(14.0)).into_any_element()
                }),
        );
    }

    page_container().child(group)
}

fn render_layout_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let cfg = p.cfg;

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
    let tw_dec = {
        let cb = p.cb.on_step_term_weight.clone();
        Arc::new(move || cb(-100))
    };
    let tw_inc = {
        let cb = p.cb.on_step_term_weight.clone();
        Arc::new(move || cb(100))
    };

    // Card 1: Window Material, Window Opacity, Pane Gap
    let card1 = settings_group(th)
        .child(
            div()
                .w_full()
                .py(px(10.0))
                .px(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(tr(lang, "Window Material", "窗口材质")),
                )
                .child(segmented_control(
                    "set-mat",
                    th,
                    vec![
                        ("none".to_string(), tr(lang, "Opaque", "实色")),
                        ("sidebar".to_string(), tr(lang, "Sidebar", "侧栏")),
                        ("frosted".to_string(), tr(lang, "Frosted", "磨砂")),
                        ("glass".to_string(), tr(lang, "Glass", "液态")),
                        ("glass-clear".to_string(), tr(lang, "Clear", "通透")),
                    ],
                    &cfg.window.material,
                    true,
                    false,
                    p.cb.on_set_material.clone(),
                )),
        )
        .child(row_sep(th))
        .child(stepper_row(
            "set-op",
            th,
            tr(lang, "Window Opacity", "窗口透明度"),
            format!("{:.0}%", cfg.window.opacity * 100.0),
            op_dec,
            op_inc,
        ))
        .child(row_sep(th))
        .child(
            div()
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(tr(lang, "Pane Gap", "面板间距")),
                )
                .child(segmented_control(
                    "set-gap",
                    th,
                    vec![(0u32, "0px"), (4, "4px"), (8, "8px"), (12, "12px")],
                    &cfg.pane_gap,
                    false,
                    true,
                    p.cb.on_set_pane_gap.clone(),
                )),
        );

    // Card 2: Typography & Dimensions
    let card2 = settings_group(th)
        .child(stepper_row(
            "set-uif",
            th,
            tr(lang, "UI Font Size", "界面字号"),
            format!("{}px", cfg.ui.font_size),
            ui_dec,
            ui_inc,
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-sbw",
            th,
            tr(lang, "Sidebar Width", "侧栏宽度"),
            format!("{}px", cfg.sidebar.width),
            sb_dec,
            sb_inc,
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-tf",
            th,
            tr(lang, "Terminal Font Size", "终端字号"),
            format!("{}px", cfg.terminal.font_size),
            tf_dec,
            tf_inc,
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-tlh",
            th,
            tr(lang, "Terminal Line Height", "终端行高"),
            format!("{:.2}", cfg.terminal.line_height),
            tl_dec,
            tl_inc,
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-tw",
            th,
            tr(lang, "Terminal Font Weight", "终端字重"),
            format!("{}", cfg.terminal.font_weight),
            tw_dec,
            tw_inc,
        ));

    page_container().child(card1).child(card2)
}

fn render_dictation_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let voice = &p.cfg.voice;
    let enabled = voice.enabled;
    let on_toggle = p.cb.on_toggle_voice.clone();

    let toggle_switch = div()
        .id("set-voice-toggle")
        .w(px(36.0))
        .h(px(20.0))
        .rounded_full()
        .p(px(2.0))
        .flex()
        .items_center()
        .when(enabled, |d| {
            d.justify_end()
                .bg(th.primary)
                .border_1()
                .border_color(th.primary)
        })
        .when(!enabled, |d| {
            d.justify_start()
                .bg(th.muted)
                .border_1()
                .border_color(with_alpha(th.border, 0.8))
        })
        .cursor(CursorStyle::PointingHand)
        .on_click(move |_, _, _| on_toggle())
        .child(
            div()
                .size(px(14.0))
                .rounded_full()
                .bg(if enabled { th.primary_fg } else { th.muted_fg }),
        );

    let group = settings_group(th)
        .child(
            div()
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(tr(lang, "Enable voice dictation", "启用语音听写")),
                )
                .child(toggle_switch),
        )
        .child(row_sep(th))
        .child(
            div()
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(tr(lang, "Trigger mode", "触发方式")),
                )
                .child(segmented_control(
                    "set-vmode",
                    th,
                    vec![
                        ("hold".to_string(), tr(lang, "Hold to talk", "按住说话")),
                        ("toggle".to_string(), tr(lang, "Tap to talk", "点击切换")),
                    ],
                    &voice.mode,
                    false,
                    false,
                    p.cb.on_set_voice_mode.clone(),
                )),
        )
        .child(row_sep(th))
        .child(
            div()
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(tr(lang, "Recognition language", "识别语言")),
                )
                .child(segmented_control(
                    "set-vlang",
                    th,
                    vec![
                        ("zh-CN".to_string(), "中文"),
                        ("en-US".to_string(), "English"),
                    ],
                    &voice.language,
                    false,
                    false,
                    p.cb.on_set_voice_lang.clone(),
                )),
        );

    page_container().child(group)
}

fn render_shortcuts_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;

    let rows: [(&'static str, &'static str); 12] = [
        (tr(lang, "Settings", "设置"), "⌘,"),
        (tr(lang, "Edit configuration", "编辑配置文件"), "⇧⌘,"),
        (tr(lang, "Search", "搜索"), "⌘K"),
        (tr(lang, "Toggle sidebar", "切换侧栏"), "⌘B"),
        (tr(lang, "New session", "新建会话"), "⌘N"),
        (tr(lang, "Split view", "分屏视图"), "⌘\\"),
        (tr(lang, "Toggle terminal", "切换终端"), "⇧⌘T"),
        (tr(lang, "Files inspector", "文件检查器"), "⇧⌘I"),
        (tr(lang, "Back", "后退"), "⌘["),
        (tr(lang, "Forward", "前进"), "⌘]"),
        (tr(lang, "Quick jump", "快速切换"), "⌘1..9"),
        (tr(lang, "Shortcuts", "快捷键"), "⌘/"),
    ];

    let mut group = settings_group(th);
    for (idx, (label, keys)) in rows.into_iter().enumerate() {
        if idx > 0 {
            group = group.child(row_sep(th));
        }
        group = group.child(
            div()
                .w_full()
                .min_h(px(38.0))
                .py(px(6.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(13.0)).text_color(th.fg).child(label))
                .child(kbd_badge(th, keys)),
        );
    }

    page_container().child(group)
}

fn render_config_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let on_toggle_ver = p.cb.on_toggle_versions.clone();
    let on_fmt = p.cb.on_format_jsonc.clone();
    let on_defaults = p.cb.on_restore_defaults.clone();
    let on_save = p.cb.on_save_jsonc.clone();
    let on_done = p.cb.on_navigate.clone();

    let toolbar = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .flex_1()
                .text_size(px(11.5))
                .font_family("JetBrainsMono Nerd Font Mono")
                .text_color(th.muted_fg)
                .child("~/.config/karas/settings.jsonc"),
        )
        .child(pill_btn(
            "set-cfg-hist",
            th,
            tr(lang, "History", "版本历史"),
            p.versions_open,
            on_toggle_ver,
        ))
        .child(pill_btn(
            "set-cfg-fmt",
            th,
            tr(lang, "Format", "格式化"),
            false,
            on_fmt,
        ))
        .child(pill_btn(
            "set-cfg-defaults",
            th,
            tr(lang, "Defaults", "恢复默认"),
            false,
            on_defaults,
        ))
        .child(
            div()
                .id("set-cfg-save")
                .px(px(11.0))
                .py(px(4.5))
                .rounded(px(6.0))
                .bg(th.primary)
                .cursor(CursorStyle::PointingHand)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.primary_fg)
                .on_click(move |_, _, _| on_save())
                .child(if p.jsonc_saved_flash {
                    tr(lang, "Saved ✓", "已保存 ✓")
                } else {
                    tr(lang, "Save", "保存")
                }),
        );

    let mut page = page_container().child(toolbar);

    // Collapsible Version History list with 1-click Restore
    if p.versions_open {
        let mut ver_group = settings_group(th);
        if p.history.is_empty() {
            ver_group = ver_group.child(
                div()
                    .py(px(10.0))
                    .px(px(12.0))
                    .text_size(px(12.0))
                    .text_color(th.muted_fg)
                    .child(tr(
                        lang,
                        "Previous versions appear here after edits.",
                        "修改配置后，此处会保留历史版本。",
                    )),
            );
        } else {
            for (idx, row) in p.history.iter().take(8).enumerate() {
                if idx > 0 {
                    ver_group = ver_group.child(row_sep(th));
                }
                let ts = chrono::DateTime::from_timestamp_millis(row.at)
                    .map(|dt| {
                        dt.with_timezone(&chrono::Local)
                            .format("%m-%d %H:%M:%S")
                            .to_string()
                    })
                    .unwrap_or_else(|| format!("#{}", idx + 1));
                let cb = p.cb.on_restore_version.clone();
                let text = row.text.clone();
                let restore_cb = Arc::new(move || cb(text.clone()));

                ver_group = ver_group.child(
                    div()
                        .w_full()
                        .py(px(7.0))
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_family("JetBrainsMono Nerd Font Mono")
                                .text_color(th.fg)
                                .child(ts),
                        )
                        .child(pill_btn(
                            format!("set-ver-restore-{idx}"),
                            th,
                            tr(lang, "Restore", "恢复"),
                            false,
                            restore_cb,
                        )),
                );
            }
        }
        page = page.child(ver_group);
    }

    // Inline error / saved notice
    if let Some(err) = p.jsonc_error {
        page = page.child(
            div()
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(7.0))
                .bg(with_alpha(th.danger, 0.14))
                .border_1()
                .border_color(with_alpha(th.danger, 0.45))
                .text_size(px(11.5))
                .text_color(th.danger)
                .child(err.to_string()),
        );
    }

    // Monospace settings.jsonc editor
    page = page.child(
        div()
            .id("set-jsonc-scroll")
            .w_full()
            .h(px(300.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(th.code_bg)
            .border_1()
            .border_color(th.border)
            .overflow_y_scroll()
            .child(p.jsonc_input.clone()),
    );

    // Bottom status + Done row
    let status_el: AnyElement = if p.jsonc_error.is_some() {
        div()
            .text_size(px(12.0))
            .text_color(th.danger)
            .child(tr(lang, "Fix JSONC syntax to apply.", "请修正 JSONC 语法后再保存。"))
            .into_any_element()
    } else if p.jsonc_saved_flash {
        div()
            .text_size(px(12.0))
            .text_color(th.success)
            .child(tr(lang, "Saved & applied.", "已保存并应用。"))
            .into_any_element()
    } else {
        div()
            .text_size(px(12.0))
            .text_color(th.muted_fg)
            .child(tr(
                lang,
                "External & AI edits hot-reload automatically.",
                "外部或 AI 修改会自动热重载。",
            ))
            .into_any_element()
    };

    page.child(
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(status_el)
            .child(
                div()
                    .id("set-cfg-done")
                    .px(px(14.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .bg(th.muted)
                    .border_1()
                    .border_color(with_alpha(th.border, 0.7))
                    .cursor(CursorStyle::PointingHand)
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.fg)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| on_done(SettingsPage::Home, -1.0))
                    .child(tr(lang, "Done", "完成")),
            ),
    )
}

fn render_about_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;

    let info_row = |label: &'static str, value: &'static str, mono: bool| {
        div()
            .w_full()
            .min_h(px(40.0))
            .py(px(8.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(div().text_size(px(13.0)).text_color(th.fg).child(label))
            .child(
                div()
                    .text_size(px(if mono { 11.5 } else { 12.0 }))
                    .when(mono, |d| d.font_family("JetBrainsMono Nerd Font Mono"))
                    .text_color(th.muted_fg)
                    .child(value),
            )
    };

    let info_group = settings_group(th)
        .child(info_row(
            tr(lang, "Version", "版本"),
            "Karas Native GPUI 0.3.0",
            false,
        ))
        .child(row_sep(th))
        .child(info_row(
            tr(lang, "Terminal Engine", "终端引擎"),
            "libghostty-vt 1.0.1 · Apple Metal",
            false,
        ))
        .child(row_sep(th))
        .child(info_row(
            tr(lang, "Runtime", "运行后端"),
            "herdr-core Unix Socket",
            false,
        ))
        .child(row_sep(th))
        .child(info_row(
            tr(lang, "Config File", "配置文件"),
            "~/.config/karas/settings.jsonc",
            true,
        ));

    let license_group = settings_group(th).child(
        div()
            .w_full()
            .py(px(10.0))
            .px(px(12.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.fg)
                    .child(tr(lang, "Open Source Licenses", "开源许可")),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(th.muted_fg)
                    .child(
                        "GPUI (Apache-2.0) · libghostty-vt (MIT) · JetBrains Mono Nerd Font (OFL 1.1) · Lucide Icons (ISC)",
                    ),
            ),
    );

    page_container().child(info_group).child(license_group)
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

pub fn render_bot_editor_modal(p: BotEditorProps<'_>) -> AnyElement {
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
                .border_color(if active {
                    th.fg
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                })
                .cursor(CursorStyle::PointingHand)
                .on_click(move |_, _, _| cb(h.clone()))
                .into_any_element()
        })
        .collect();

    let backdrop = div()
        .id("bot-modal-bg")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.50))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_close_bg())
        .child(modal_card_glide(
            "bot-modal-glide",
            div()
                .id("bot-modal-card")
                .w(px(480.0))
                .rounded(px(14.0))
                .bg(th.popover)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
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
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_close_x())
                                .child(svg_icon("icons/x.svg", 14.5, th.muted_fg)),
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
        ));
    modal_backdrop_fade("bot-editor-backdrop-fade", backdrop)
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

pub fn render_new_chat_modal(p: NewChatModalProps<'_>) -> AnyElement {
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

    let backdrop = div()
        .id("new-chat-bg")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.50))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_close_bg())
        .child(modal_card_glide(
            "new-chat-glide",
            div()
                .id("new-chat-card")
                .w(px(460.0))
                .rounded(px(14.0))
                .bg(th.popover)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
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
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_close_x())
                                .child(svg_icon("icons/x.svg", 14.5, th.muted_fg)),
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
        ));
    modal_backdrop_fade("new-chat-backdrop-fade", backdrop)
}

// =========================================================================
// Command Palette / Quick Switcher Modal (Cmd+Shift+P)
// =========================================================================

#[derive(Debug, Clone)]
pub enum PaletteAction {
    SelectPane(String),
    SelectBot(String),
    SwitchSurface(crate::chat_view::ActiveSurface),
    ToggleSidebar,
    ToggleInspector,
    OpenFilesTree,
    OpenSettings,
    OpenSettingsConfig,
    OpenNewChat,
    OpenFind,
    CompactContext,
    JumpNextAttention,
    ApplyTheme(String),
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub id: String,
    pub category: &'static str,
    pub title: String,
    pub subtitle: String,
    pub shortcut: Option<&'static str>,
    pub icon: &'static str,
    pub action: PaletteAction,
}

/// Case-insensitive fuzzy-prefix & substring matcher returning filtered items in relevance order.
pub fn filter_palette_items<'a>(items: &'a [PaletteItem], query: &str) -> Vec<&'a PaletteItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return items.iter().take(24).collect();
    }
    let mut scored: Vec<(u8, usize, &'a PaletteItem)> = Vec::new();
    for (idx, it) in items.iter().enumerate() {
        let tl = it.title.to_lowercase();
        let sl = it.subtitle.to_lowercase();
        let cl = it.category.to_lowercase();
        let rank = if tl.starts_with(&q) {
            0
        } else if tl.contains(&q) {
            1
        } else if sl.contains(&q) || cl.contains(&q) {
            2
        } else {
            // Ordered subsequence fuzzy match across title.
            let mut qi = q.chars().peekable();
            for c in tl.chars() {
                if qi.peek() == Some(&c) {
                    qi.next();
                }
            }
            if qi.peek().is_none() {
                3
            } else {
                continue;
            }
        };
        scored.push((rank, idx, it));
    }
    scored.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    scored.into_iter().take(24).map(|(_, _, it)| it).collect()
}

pub struct CommandPaletteProps<'a> {
    pub input: Entity<KarasTextInput>,
    pub items: &'a [&'a PaletteItem],
    pub selected_idx: usize,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_pick: Arc<dyn Fn(PaletteAction) + 'static>,
}

pub fn render_command_palette_modal(p: CommandPaletteProps<'_>) -> AnyElement {
    let th = p.theme;
    let lang = p.lang;
    let on_close_bg = p.on_close.clone();
    let sel_clamped = if p.items.is_empty() {
        0
    } else {
        p.selected_idx % p.items.len()
    };

    let mut rows: Vec<AnyElement> = Vec::new();
    if p.items.is_empty() {
        rows.push(
            div()
                .px(px(14.0))
                .py(px(20.0))
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .text_center()
                .child(tr(lang, "No matching commands or sessions", "无匹配的命令或会话"))
                .into_any_element(),
        );
    } else {
        let mut last_cat = "";
        for (idx, item) in p.items.iter().enumerate() {
            if item.category != last_cat {
                last_cat = item.category;
                rows.push(
                    div()
                        .px(px(10.0))
                        .pt(px(if idx == 0 { 4.0 } else { 9.0 }))
                        .pb(px(3.0))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(with_alpha(th.muted_fg, 0.72))
                        .child(item.category)
                        .into_any_element(),
                );
            }
            let active = idx == sel_clamped;
            let act = item.action.clone();
            let cb = p.on_pick.clone();
            rows.push(
                div()
                    .id(SharedString::from(format!("pal-item-{idx}-{}", item.id)))
                    .h(px(34.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .cursor(CursorStyle::PointingHand)
                    .bg(if active {
                        th.selected
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    })
                    .hover(move |s| s.bg(th.hover))
                    .active(|s| s.opacity(0.74))
                    .on_click(move |_, _, _| cb(act.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .child(svg_icon(
                                item.icon,
                                13.5,
                                if active { th.fg } else { th.muted_fg },
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_shrink(1.0)
                                    .text_size(px(12.5))
                                    .font_weight(if active {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if active {
                                        th.fg
                                    } else {
                                        with_alpha(th.fg, 0.86)
                                    })
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(item.title.clone()),
                            )
                            .when(!item.subtitle.is_empty(), |d| {
                                d.child(
                                    div()
                                        .min_w_0()
                                        .flex_shrink(1.0)
                                        .text_size(px(11.0))
                                        .text_color(with_alpha(th.muted_fg, 0.68))
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(item.subtitle.clone()),
                                )
                            }),
                    )
                    .when_some(item.shortcut, |d, kb| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.5))
                                .py(px(1.5))
                                .rounded(px(4.5))
                                .bg(with_alpha(th.fg, if th.dark { 0.08 } else { 0.06 }))
                                .text_size(px(10.0))
                                .font_family("JetBrainsMono Nerd Font Mono")
                                .text_color(th.muted_fg)
                                .child(kb),
                        )
                    })
                    .into_any_element(),
            );
        }
    }

    let card = div()
        .id("command-palette-card")
        .w(px(540.0))
        .max_h(px(440.0))
        .rounded(px(14.0))
        .bg(th.popover)
        .border_1()
        .border_color(with_alpha(th.border, 0.95))
        .shadow_lg()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .px(px(14.0))
                .py(px(11.0))
                .border_b_1()
                .border_color(with_alpha(th.divider, 0.80))
                .flex()
                .items_center()
                .gap(px(9.0))
                .child(svg_icon("icons/search.svg", 14.5, th.muted_fg))
                .child(div().flex_1().min_w_0().child(p.input.clone()))
                .child(
                    div()
                        .px(px(5.5))
                        .py(px(1.5))
                        .rounded(px(4.5))
                        .bg(with_alpha(th.fg, if th.dark { 0.08 } else { 0.06 }))
                        .text_size(px(10.0))
                        .font_family("JetBrainsMono Nerd Font Mono")
                        .text_color(th.muted_fg)
                        .child("Esc"),
                ),
        )
        .child(
            div()
                .id("palette-list-scroll")
                .flex_1()
                .min_h_0()
                .p(px(6.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .children(rows),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(7.0))
                .border_t_1()
                .border_color(with_alpha(th.divider, 0.70))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(10.5))
                .text_color(with_alpha(th.muted_fg, 0.65))
                .child(tr(lang, "↑↓ Navigate · ↵ Run · Esc Close", "↑↓ 选择 · ↵ 执行 · Esc 关闭"))
                .child("⌘⇧P"),
        );

    let backdrop = div()
        .id("command-palette-bg")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.44))
        .pt(px(86.0))
        .flex()
        .items_start()
        .justify_center()
        .on_click(move |_, _, _| on_close_bg())
        .child(modal_card_glide("command-palette-glide", card));

    modal_backdrop_fade("command-palette-backdrop", backdrop)
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    #[test]
    fn filter_palette_items_ranks_prefix_over_substring_and_fuzzy() {
        let items = vec![
            PaletteItem {
                id: "1".into(),
                category: "Actions",
                title: "Open Settings".into(),
                subtitle: "preferences".into(),
                shortcut: Some("⌘,"),
                icon: "icons/settings.svg",
                action: PaletteAction::OpenSettings,
            },
            PaletteItem {
                id: "2".into(),
                category: "Actions",
                title: "Split View".into(),
                subtitle: "chat terminal".into(),
                shortcut: Some("⌘\\"),
                icon: "icons/columns-2.svg",
                action: PaletteAction::SwitchSurface(crate::chat_view::ActiveSurface::Split),
            },
            PaletteItem {
                id: "3".into(),
                category: "Themes",
                title: "Paper Light".into(),
                subtitle: "theme".into(),
                shortcut: None,
                icon: "icons/sparkles.svg",
                action: PaletteAction::ApplyTheme("paper".into()),
            },
        ];
        let res = filter_palette_items(&items, "sp");
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id, "2");

        let fuzzy = filter_palette_items(&items, "pl");
        assert!(fuzzy.iter().any(|it| it.id == "3"));
    }
}
