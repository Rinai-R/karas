//! Karas settings, bot editor, new session launcher and command palette modals.
//!
//! Settings are grouped cards on pages that slide in from the side they lead to:
//! - Home: appearance, theme, language, and the way to everything else.
//! - Window & fonts, Conversation, and the font list both lead to.
//! - Theme, Dictation, Shortcuts, Config (`settings.jsonc` with its version history), About.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, CursorStyle, Div, Entity, FontWeight, MouseButton, SharedString, div, hsla,
    prelude::*, px, uniform_list,
};
use karas_core::config::{KarasConfig, THEME_PRESETS, ThemePreset, VersionRow};
use karas_core::i18n::{Lang, tr};
use karas_core::workspace::{BOT_COLORS, BOT_PRESETS, KarasBot};

use crate::mark::Key;
use crate::components::{KarasTextInput, svg_icon};
use crate::motion::{
    SegmentedItem, modal_backdrop_fade, modal_card_glide, popover_entrance,
    segmented_pill_control, slide_page_entrance, spring_width, toggle_switch, tooltip_view,
};
use crate::sidebar::render_bot_avatar;
use crate::terminal_view::resolve_terminal_font;
use crate::theme::{KarasTheme, font_family, hex_to_hsla, with_alpha};

/// The three places whose font can be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSlot {
    Ui,
    Chat,
    Terminal,
}

impl FontSlot {
    fn value(self, cfg: &KarasConfig) -> &str {
        match self {
            Self::Ui => &cfg.ui.font,
            Self::Chat => &cfg.chat.font,
            Self::Terminal => &cfg.terminal.font,
        }
    }

    fn set(self, cfg: &mut KarasConfig, font: String) {
        match self {
            Self::Ui => cfg.ui.font = font,
            Self::Chat => cfg.chat.font = font,
            Self::Terminal => cfg.terminal.font = font,
        }
    }

    /// Values offered above the installed fonts.
    fn defaults(self) -> &'static [&'static str] {
        match self {
            Self::Ui => &["System"],
            Self::Chat => &["", "System"],
            Self::Terminal => &["JetBrains Mono"],
        }
    }

    fn default_label(self, lang: Lang, value: &str) -> String {
        match value {
            "" => tr(lang, "Same as interface", "跟随界面字体"),
            "JetBrains Mono" => tr(lang, "JetBrains Mono (built in)", "JetBrains Mono（内置）"),
            _ => tr(lang, "System", "系统默认"),
        }
        .to_string()
    }

    /// The family that value is drawn with.
    fn face(self, value: &str) -> SharedString {
        match self {
            Self::Terminal => resolve_terminal_font(value),
            _ => font_family(value),
        }
    }

    fn nav_id(self) -> &'static str {
        match self {
            Self::Ui => "set-nav-font-ui",
            Self::Chat => "set-nav-font-chat",
            Self::Terminal => "set-nav-font-term",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Home,
    Theme,
    Layout,
    Chat,
    Font(FontSlot),
    Skills,
    Dictation,
    Shortcuts,
    Config,
    About,
}

impl SettingsPage {
    /// Where the back button leads.
    fn parent(self) -> Self {
        match self {
            Self::Font(FontSlot::Chat) => Self::Chat,
            Self::Font(_) => Self::Layout,
            _ => Self::Home,
        }
    }
}

pub type ConfigChange = Box<dyn FnOnce(&mut KarasConfig) + 'static>;

pub struct SettingsModalCallbacks {
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_navigate: Arc<dyn Fn(SettingsPage, f32) + 'static>, // dir: +1.0 forward, -1.0 back
    /// Changes the settings and saves them.
    pub on_edit: Arc<dyn Fn(ConfigChange) + 'static>,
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
    pub fonts: &'a Rc<[String]>,
    pub font_search: Entity<KarasTextInput>,
    pub font_query: &'a str,
    pub cb: SettingsModalCallbacks,
}

impl SettingsModalProps<'_> {
    /// A callback that makes this change to the settings.
    fn edit(&self, change: impl Fn(&mut KarasConfig) + Clone + 'static) -> Arc<dyn Fn() + 'static> {
        let on_edit = self.cb.on_edit.clone();
        Arc::new(move || on_edit(Box::new(change.clone())))
    }

    /// The same for a control that picks a value.
    fn edit_value<T: 'static>(&self, change: fn(&mut KarasConfig, T)) -> Arc<dyn Fn(T) + 'static> {
        let on_edit = self.cb.on_edit.clone();
        Arc::new(move |value| on_edit(Box::new(move |c| change(c, value))))
    }
}

fn page_title(page: SettingsPage, lang: Lang) -> &'static str {
    match page {
        SettingsPage::Home => tr(lang, "Settings", "设置"),
        SettingsPage::Theme => tr(lang, "Theme", "主题"),
        SettingsPage::Layout => tr(lang, "Window & fonts", "窗口与字体"),
        SettingsPage::Chat => tr(lang, "Conversation", "对话"),
        SettingsPage::Font(FontSlot::Ui) => tr(lang, "Interface font", "界面字体"),
        SettingsPage::Font(FontSlot::Chat) => tr(lang, "Conversation font", "对话字体"),
        SettingsPage::Font(FontSlot::Terminal) => tr(lang, "Terminal font", "终端字体"),
        SettingsPage::Skills => tr(lang, "Skills", "技能"),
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

/// Alma's segmented control: equal segments, a thumb that glides between them. `seg_w` is measured
/// from the longest label when not given.
fn segmented_control<T: Clone + PartialEq + 'static>(
    id_prefix: &'static str,
    th: KarasTheme,
    items: Vec<(T, &'static str)>,
    current: &T,
    seg_w: Option<f32>,
    on_pick: Arc<dyn Fn(T) + 'static>,
) -> AnyElement {
    let label_w = |s: &str| {
        s.chars()
            .map(|c| if c.is_ascii() { 6.6 } else { 11.5 })
            .sum::<f32>()
    };
    let seg_w = seg_w.unwrap_or_else(|| {
        items.iter().map(|(_, l)| label_w(l)).fold(0.0, f32::max).ceil() + 22.0
    });
    let active = items.iter().position(|(v, _)| v == current).unwrap_or(0);
    let (values, segments): (Vec<T>, Vec<SegmentedItem>) = items
        .into_iter()
        .enumerate()
        .map(|(i, (value, label))| {
            let segment = SegmentedItem {
                id: SharedString::from(format!("{id_prefix}-{i}")),
                icon: None,
                label: Some(label.into()),
                tooltip: None,
            };
            (value, segment)
        })
        .unzip();
    segmented_pill_control(
        SharedString::from(format!("{id_prefix}-thumb")),
        segments,
        active,
        seg_w,
        28.0,
        th,
        Arc::new(move |i| {
            if i != active {
                on_pick(values[i].clone());
            }
        }),
    )
}

fn nav_row(
    id: &'static str,
    th: KarasTheme,
    label: &'static str,
    detail: impl IntoElement,
    on_click: Arc<dyn Fn() + 'static>,
) -> gpui::Stateful<Div> {
    div()
        .key(id)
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
        .key(id)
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
                        .key(SharedString::from(format!("{id_prefix}-dec")))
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
                        .key(SharedString::from(format!("{id_prefix}-inc")))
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
        SettingsPage::Chat => render_chat_page(&p),
        SettingsPage::Font(slot) => render_font_page(&p, slot),
        SettingsPage::Skills => render_skills_page(&p),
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
            let parent = p.page.parent();
            d.child(
                div()
                    .key("settings-back-btn")
                    .size(px(28.0))
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .on_click(move |_, _, _| nav(parent, -1.0))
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
                .key("settings-close-btn")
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
        .key("settings-modal-card")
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
                .key("settings-body-scroll")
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
        .key("settings-modal-backdrop")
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
                    None,
                    p.edit_value(|c, v| c.appearance = v),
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
                    vec![
                        ("system".to_string(), tr(lang, "System", "跟随系统")),
                        ("zh".to_string(), "简体中文"),
                        ("en".to_string(), "English"),
                    ],
                    &cfg.language,
                    None,
                    p.edit_value(|c, v| c.language = v),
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

    let chat_detail = format!(
        "{}px · {}",
        cfg.chat.font_size,
        if cfg.chat.expand == Default::default() {
            tr(lang, "folded", "默认折叠")
        } else {
            tr(lang, "partly unfolded", "部分展开")
        }
    );
    let nav_chat = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Chat, 1.0))
    };
    let s = &cfg.skills;
    let skills_on = [s.openui, s.diagrams, s.workspace, s.topic].into_iter().filter(|on| *on).count();
    let skills_detail = match (skills_on, lang) {
        (0, _) => tr(lang, "Off", "已关闭").to_string(),
        (n, Lang::Zh) => format!("已开启 {n} 项"),
        (n, _) => format!("{n} on"),
    };
    let nav_skills = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Skills, 1.0))
    };

    let group2 = settings_group(th)
        .child(nav_row(
            "set-nav-layout",
            th,
            tr(lang, "Window & fonts", "窗口与字体"),
            div()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(layout_summary),
            nav_layout,
        ))
        .child(row_sep(th))
        .child(nav_row(
            "set-nav-chat",
            th,
            tr(lang, "Conversation", "对话"),
            div()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(chat_detail),
            nav_chat,
        ))
        .child(row_sep(th))
        .child(nav_row(
            "set-nav-skills",
            th,
            tr(lang, "Skills", "技能"),
            div()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(skills_detail),
            nav_skills,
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
            .key("set-nav-config")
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
                .key("set-nav-about")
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
        let preset_id = preset.id;
        let cb = p.edit(move |c| {
            c.theme = preset_id.to_string();
            if preset_id == "paper" {
                c.appearance = "light".to_string();
            } else if c.appearance == "light" {
                c.appearance = "dark".to_string();
            }
        });
        let mode_lbl = if preset.light {
            tr(lang, "Light", "浅色")
        } else {
            tr(lang, "Dark", "深色")
        };

        group = group.child(
            div()
                .key(SharedString::from(format!("set-theme-{}", preset.id)))
                .w_full()
                .min_h(px(42.0))
                .py(px(8.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(with_alpha(th.muted, 0.5)))
                .on_click(move |_, _, _| cb())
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

fn setting_row(th: KarasTheme, label: &'static str, control: impl IntoElement) -> Div {
    div()
        .w_full()
        .min_h(px(42.0))
        .py(px(7.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(div().text_size(px(13.0)).text_color(th.fg).child(label))
        .child(control)
}

fn switch_row(
    id: &'static str,
    th: KarasTheme,
    label: &'static str,
    detail: Option<&'static str>,
    on: bool,
    on_toggle: Arc<dyn Fn() + 'static>,
) -> Div {
    div()
        .w_full()
        .min_h(px(42.0))
        .py(px(8.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(13.0)).text_color(th.fg).child(label))
                .children(detail.map(|d| {
                    div().text_size(px(11.5)).text_color(th.muted_fg).child(d)
                })),
        )
        .child(toggle_switch(id, on, th, on_toggle))
}

fn group_title(th: KarasTheme, label: &'static str) -> Div {
    div()
        .px(px(4.0))
        .mb(px(-6.0))
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.muted_fg)
        .child(label)
}

/// Row that leads to the font list, showing the current font in its own face.
fn font_row(p: &SettingsModalProps<'_>, slot: FontSlot, label: &'static str) -> impl IntoElement {
    let value = slot.value(p.cfg);
    let shown = if value.is_empty() || value.eq_ignore_ascii_case("system") {
        slot.default_label(p.lang, value)
    } else {
        value.to_string()
    };
    let nav = p.cb.on_navigate.clone();
    nav_row(
        slot.nav_id(),
        p.theme,
        label,
        div()
            .text_size(px(12.5))
            .text_color(p.theme.muted_fg)
            .when(!value.is_empty(), |d| d.font_family(slot.face(value)))
            .child(shown),
        Arc::new(move || nav(SettingsPage::Font(slot), 1.0)),
    )
}

fn step(value: u32, delta: i32, min: i32, max: i32) -> u32 {
    (value as i32 + delta).clamp(min, max) as u32
}

/// Steps by twentieths without collecting rounding errors.
fn step_f(value: f64, delta: f64, min: f64, max: f64) -> f64 {
    (((value + delta) * 20.0).round() / 20.0).clamp(min, max)
}

fn render_layout_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let cfg = p.cfg;

    let mut window = settings_group(th).child(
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
                    .child(tr(lang, "Window material", "窗口材质")),
            )
            .child(segmented_control(
                "set-mat",
                th,
                vec![
                    ("none".to_string(), tr(lang, "Opaque", "实色")),
                    ("sidebar".to_string(), tr(lang, "Sidebar", "侧栏")),
                    ("frosted".to_string(), tr(lang, "Frosted", "磨砂")),
                    ("glass".to_string(), tr(lang, "Glass", "玻璃")),
                    ("glass-clear".to_string(), tr(lang, "Clear", "通透")),
                ],
                &cfg.window.material,
                Some(85.0),
                p.edit_value(|c, v| c.window.material = v),
            ))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(th.muted_fg)
                    .child(match cfg.window.material.as_str() {
                        "sidebar" => tr(lang, "Only the sidebar shows a blurred desktop.", "只有侧栏透出模糊的桌面。"),
                        "frosted" => tr(lang, "The whole window is frosted, text areas least.", "整窗毛玻璃，正文区域透得最少。"),
                        "glass" => tr(lang, "The whole window lets more of the desktop through.", "整窗毛玻璃，透出更多桌面。"),
                        "glass-clear" => tr(lang, "The most see-through.", "透明度最高的一档。"),
                        _ => tr(lang, "No transparency.", "不透明。"),
                    }),
            ),
    );
    if cfg.window.material != "none" {
        window = window.child(row_sep(th)).child(stepper_row(
            "set-op",
            th,
            tr(lang, "Material opacity", "材质不透明度"),
            format!("{:.0}%", cfg.window.opacity * 100.0),
            p.edit(|c| c.window.opacity = step_f(c.window.opacity, -0.05, 0.35, 1.0)),
            p.edit(|c| c.window.opacity = step_f(c.window.opacity, 0.05, 0.35, 1.0)),
        ));
    }
    let window = window
        .child(row_sep(th))
        .child(setting_row(
            th,
            tr(lang, "Pane gap", "面板间距"),
            segmented_control(
                "set-gap",
                th,
                vec![(0u32, "0"), (4, "4"), (8, "8"), (12, "12")],
                &cfg.pane_gap,
                Some(38.0),
                p.edit_value(|c, v| c.pane_gap = v),
            ),
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-sbw",
            th,
            tr(lang, "Sidebar width", "侧栏宽度"),
            format!("{}px", cfg.sidebar.width),
            p.edit(|c| c.sidebar.width = step(c.sidebar.width, -16, 210, 380)),
            p.edit(|c| c.sidebar.width = step(c.sidebar.width, 16, 210, 380)),
        ));

    let interface = settings_group(th)
        .child(font_row(p, FontSlot::Ui, tr(lang, "Font", "字体")))
        .child(row_sep(th))
        .child(stepper_row(
            "set-uif",
            th,
            tr(lang, "Size", "字号"),
            format!("{}px", cfg.ui.font_size),
            p.edit(|c| c.ui.font_size = step(c.ui.font_size, -1, 10, 22)),
            p.edit(|c| c.ui.font_size = step(c.ui.font_size, 1, 10, 22)),
        ));

    let terminal = settings_group(th)
        .child(font_row(p, FontSlot::Terminal, tr(lang, "Font", "字体")))
        .child(row_sep(th))
        .child(stepper_row(
            "set-tf",
            th,
            tr(lang, "Size", "字号"),
            format!("{}px", cfg.terminal.font_size),
            p.edit(|c| c.terminal.font_size = step(c.terminal.font_size, -1, 8, 32)),
            p.edit(|c| c.terminal.font_size = step(c.terminal.font_size, 1, 8, 32)),
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-tlh",
            th,
            tr(lang, "Line height", "行高"),
            format!("{:.2}", cfg.terminal.line_height),
            p.edit(|c| c.terminal.line_height = step_f(c.terminal.line_height, -0.05, 0.8, 2.0)),
            p.edit(|c| c.terminal.line_height = step_f(c.terminal.line_height, 0.05, 0.8, 2.0)),
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-tw",
            th,
            tr(lang, "Weight", "字重"),
            format!("{}", cfg.terminal.font_weight),
            p.edit(|c| c.terminal.font_weight = step(c.terminal.font_weight, -100, 200, 700)),
            p.edit(|c| c.terminal.font_weight = step(c.terminal.font_weight, 100, 200, 700)),
        ));

    page_container()
        .child(window)
        .child(group_title(th, tr(lang, "Interface text", "界面文字")))
        .child(interface)
        .child(group_title(th, tr(lang, "Terminal text", "终端文字")))
        .child(terminal)
}

fn render_chat_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let chat = &p.cfg.chat;

    let text = settings_group(th)
        .child(font_row(p, FontSlot::Chat, tr(lang, "Font", "字体")))
        .child(row_sep(th))
        .child(stepper_row(
            "set-chat-size",
            th,
            tr(lang, "Size", "字号"),
            format!("{}px", chat.font_size),
            p.edit(|c| c.chat.font_size = step(c.chat.font_size, -1, 10, 24)),
            p.edit(|c| c.chat.font_size = step(c.chat.font_size, 1, 10, 24)),
        ));

    let e = &chat.expand;
    let expand = settings_group(th)
        .child(switch_row(
            "set-exp-think",
            th,
            tr(lang, "Reasoning", "思考过程"),
            None,
            e.thinking,
            p.edit(|c| c.chat.expand.thinking = !c.chat.expand.thinking),
        ))
        .child(row_sep(th))
        .child(switch_row(
            "set-exp-read",
            th,
            tr(lang, "Reading and searching", "读取与搜索"),
            Some("Read · Grep · Glob · WebFetch"),
            e.read,
            p.edit(|c| c.chat.expand.read = !c.chat.expand.read),
        ))
        .child(row_sep(th))
        .child(switch_row(
            "set-exp-edit",
            th,
            tr(lang, "Edits", "文件修改"),
            Some("Edit · Write · apply_patch"),
            e.edit,
            p.edit(|c| c.chat.expand.edit = !c.chat.expand.edit),
        ))
        .child(row_sep(th))
        .child(switch_row(
            "set-exp-bash",
            th,
            tr(lang, "Commands", "命令执行"),
            Some("Bash · exec_command · eval"),
            e.bash,
            p.edit(|c| c.chat.expand.bash = !c.chat.expand.bash),
        ))
        .child(row_sep(th))
        .child(switch_row(
            "set-exp-other",
            th,
            tr(lang, "Other tools", "其他工具"),
            Some("Task · Todo · MCP"),
            e.other,
            p.edit(|c| c.chat.expand.other = !c.chat.expand.other),
        ));

    page_container()
        .child(group_title(th, tr(lang, "Conversation text", "对话文字")))
        .child(text)
        .child(group_title(th, tr(lang, "Unfolded by default", "默认展开")))
        .child(expand)
}

fn render_skills_page(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang, on) = (p.theme, p.lang, &p.cfg.skills);
    let list = settings_group(th)
        .child(switch_row(
            "set-skill-openui",
            th,
            tr(lang, "Cards and forms", "卡片与表单"),
            Some(tr(lang, "OpenUI: tables, charts, forms to fill in", "OpenUI：表格、图表、可填写的表单")),
            on.openui,
            p.edit(|c| c.skills.openui = !c.skills.openui),
        ))
        .child(row_sep(th))
        .child(switch_row(
            "set-skill-diagrams",
            th,
            tr(lang, "Diagrams and formulas", "图示与公式"),
            Some("Mermaid · SVG · LaTeX"),
            on.diagrams,
            p.edit(|c| c.skills.diagrams = !c.skills.diagrams),
        ))
        .child(row_sep(th))
        .child(switch_row(
            "set-skill-workspace",
            th,
            tr(lang, "Workspaces", "工作区"),
            Some(tr(lang, "Arrange the sidebar and start sessions", "整理侧边栏、启动会话")),
            on.workspace,
            p.edit(|c| c.skills.workspace = !c.skills.workspace),
        ))
        .child(row_sep(th))
        .child(switch_row(
            "set-skill-topic",
            th,
            tr(lang, "Topics", "话题"),
            Some(tr(lang, "Start and join group chats", "发起和加入多人讨论")),
            on.topic,
            p.edit(|c| c.skills.topic = !c.skills.topic),
        ));
    page_container()
        .child(group_title(th, tr(lang, "What agents know about Karas", "让智能体知道 Karas 能做什么")))
        .child(list)
        .child(div().px(px(4.0)).text_size(px(11.5)).text_color(th.muted_fg).child(tr(
            lang,
            "Applies to sessions started from Karas from now on. omp, Claude Code, Codex and pi are told.",
            "对之后从 Karas 新开的会话生效，支持 omp、Claude Code、Codex 和 pi。",
        )))
}

/// Fixed-pitch families go by their names: measuring every installed font takes seconds. One that
/// turns out proportional is replaced by the bundled font when the terminal is drawn.
fn looks_monospaced(name: &str) -> bool {
    const MARKS: &[&str] = &[
        "mono", "code", "menlo", "monaco", "courier", "consolas", "hack", "iosevka", "terminal",
        "fixed", "等宽",
    ];
    let lower = name.to_lowercase();
    !lower.contains("unicode") && MARKS.iter().any(|m| lower.contains(m))
}

const FONT_ROW_H: f32 = 34.0;

fn render_font_page(p: &SettingsModalProps<'_>, slot: FontSlot) -> Div {
    let th = p.theme;
    let current = slot.value(p.cfg).to_string();
    let query = p.font_query.trim().to_lowercase();

    // The value to store, and what to call it.
    let mut rows: Vec<(String, String)> = Vec::new();
    if query.is_empty() {
        rows.extend(
            slot.defaults()
                .iter()
                .map(|v| (v.to_string(), slot.default_label(p.lang, v))),
        );
    }
    rows.extend(
        p.fonts
            .iter()
            .filter(|n| slot != FontSlot::Terminal || looks_monospaced(n))
            .filter(|n| query.is_empty() || n.to_lowercase().contains(&query))
            .map(|n| (n.clone(), n.clone())),
    );
    let count = rows.len();
    let list_h = (count as f32 * FONT_ROW_H).clamp(FONT_ROW_H, 420.0);
    let edit = p.cb.on_edit.clone();

    let list = uniform_list("set-font-list", count, move |range, _, _| {
        range
            .map(|i| {
                let (value, label) = rows[i].clone();
                let selected = value.eq_ignore_ascii_case(&current);
                let edit = edit.clone();
                let face = (!value.is_empty()).then(|| slot.face(&value));
                div()
                    .key(("set-font", i))
                    .w_full()
                    .h(px(FONT_ROW_H))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(with_alpha(th.muted, 0.5)))
                    .on_click(move |_, _, _| {
                        let value = value.clone();
                        edit(Box::new(move |c| slot.set(c, value)));
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(13.0))
                            .text_color(th.fg)
                            .when_some(face, |d, f| d.font_family(f))
                            .child(label),
                    )
                    .when(selected, |d| {
                        d.child(svg_icon("icons/check.svg", 14.0, th.primary))
                    })
            })
            .collect::<Vec<_>>()
    })
    .w_full()
    .h(px(list_h));

    page_container()
        .child(
            div()
                .w_full()
                .h(px(32.0))
                .px(px(10.0))
                .rounded(px(8.0))
                .bg(with_alpha(th.fg, 0.05))
                .border_1()
                .border_color(with_alpha(th.border, 0.65))
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(svg_icon("icons/search.svg", 13.0, th.muted_fg))
                .child(div().flex_1().min_w_0().child(p.font_search.clone())),
        )
        .child(if count == 0 {
            div()
                .py(px(28.0))
                .text_center()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(tr(p.lang, "No matching font", "没有匹配的字体"))
        } else {
            settings_group(th).child(list)
        })
}

fn render_dictation_page(p: &SettingsModalProps<'_>) -> Div {
    let th = p.theme;
    let lang = p.lang;
    let voice = &p.cfg.voice;

    let group = settings_group(th)
        .child(switch_row(
            "set-voice-toggle",
            th,
            tr(lang, "Enable voice dictation", "启用语音听写"),
            Some(tr(
                lang,
                "Adds a microphone to the message box",
                "在输入框里显示麦克风按钮",
            )),
            voice.enabled,
            p.edit(|c| c.voice.enabled = !c.voice.enabled),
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
                    None,
                    p.edit_value(|c, v| c.voice.mode = v),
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
                    None,
                    p.edit_value(|c, v| c.voice.language = v),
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
                .key("set-cfg-save")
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
                    .key("set-cfg-done")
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
// Bot Editor Modal (Create / Edit / Delete Bot)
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
    let on_save = p.on_save.clone();
    let has_photo = p.draft.photo().is_some();

    let label = |text: &'static str| {
        div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(th.muted_fg).child(text)
    };
    let field = |id: &'static str, input: &Entity<KarasTextInput>, min_h: f32| {
        let focus = input.clone();
        div()
            .key(id)
            .px(px(10.0))
            .py(px(7.0))
            .min_h(px(min_h))
            .rounded(px(8.0))
            .bg(th.muted)
            .border_1()
            .border_color(th.border)
            .cursor(CursorStyle::IBeam)
            // The text itself is only as tall as what is written.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let handle = focus.read(cx).focus_handle.clone();
                window.focus(&handle, cx);
            })
            .child(input.clone())
    };
    // One of the avatars to choose from, ringed when it is the bot's.
    let choice = |id: SharedString, chosen: bool, face: AnyElement| {
        div()
            .key(id)
            .size(px(42.0))
            .flex_shrink_0()
            .rounded_full()
            .border_2()
            .border_color(if chosen { th.primary } else { hsla(0.0, 0.0, 0.0, 0.0) })
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .when(!chosen, |d| d.hover(move |s| s.border_color(with_alpha(th.fg, 0.22))))
            .active(|s| s.opacity(0.74))
            .child(face)
    };

    let photo_face = if has_photo {
        render_bot_avatar(p.draft, 34.0, th)
    } else {
        div()
            .size(px(34.0))
            .rounded_full()
            .border_1()
            .border_dashed()
            .border_color(with_alpha(th.muted_fg, 0.6))
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon("icons/image.svg", 15.0, th.muted_fg))
            .into_any_element()
    };
    let photo_tip = if has_photo {
        tr(lang, "Choose another picture…", "换一张图片…")
    } else {
        tr(lang, "Upload a picture…", "上传图片…")
    };
    let mut faces = vec![
        choice("bot-photo".into(), has_photo, photo_face)
            .tooltip(tooltip_view(photo_tip, None, th))
            .on_click(move |_, _, _| on_pick()),
    ];
    let glyph = p.draft.glyph();
    for (name, emoji) in BOT_PRESETS {
        let preview = KarasBot {
            color: p.draft.color.clone(),
            image: emoji.to_string(),
            ..Default::default()
        };
        let on_set = p.on_set_preset.clone();
        faces.push(
            choice(
                format!("bot-pre-{name}").into(),
                !has_photo && glyph == *emoji,
                render_bot_avatar(&preview, 34.0, th),
            )
            .on_click(move |_, _, _| on_set(emoji.to_string())),
        );
    }

    let colors = BOT_COLORS.iter().map(|hex| {
        let chosen = p.draft.color == *hex;
        let on_set = p.on_set_color.clone();
        div()
            .key(SharedString::from(format!("bot-col-{hex}")))
            .size(px(24.0))
            .rounded_full()
            .border_2()
            .border_color(if chosen { hex_to_hsla(hex) } else { hsla(0.0, 0.0, 0.0, 0.0) })
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .when(!chosen, |d| d.hover(move |s| s.border_color(with_alpha(th.fg, 0.22))))
            .on_click(move |_, _, _| on_set(hex.to_string()))
            .child(div().size(px(14.0)).rounded_full().bg(hex_to_hsla(hex)))
    });

    let backdrop = div()
        .key("bot-modal-bg")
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
                .key("bot-modal-card")
                .w(px(480.0))
                .rounded(px(14.0))
                .bg(th.popover)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(18.0))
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
                                    tr(lang, "New bot", "新建机器人")
                                } else {
                                    tr(lang, "Edit bot", "编辑机器人")
                                }),
                        )
                        .child(
                            div()
                                .key("bot-close-x")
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
                        .child(render_bot_avatar(p.draft, 56.0, th))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(label(tr(lang, "Name", "名称")))
                                .child(field("bot-name", &p.name_input, 32.0)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(label(tr(lang, "Avatar", "头像")))
                        .child(div().ml(px(-3.0)).flex().gap(px(6.0)).children(faces)),
                )
                // A picture covers it.
                .when(!has_photo, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(label(tr(lang, "Avatar background", "头像底色")))
                            .child(div().flex().gap(px(4.0)).children(colors)),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(label(tr(lang, "Instructions", "指令")))
                        .child(field("bot-prompt", &p.prompt_input, 92.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(with_alpha(th.muted_fg, 0.8))
                                .child(tr(
                                    lang,
                                    "Every session this bot starts follows them. Changes apply to new sessions.",
                                    "这个机器人新开的每个会话都会遵守。改动只对之后新开的会话生效。",
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(if let Some(del) = p.on_delete {
                            div()
                                .key("bot-del-btn")
                                .ml(px(-10.0))
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.0))
                                .text_color(th.danger)
                                .hover(move |s| s.bg(with_alpha(th.danger, 0.14)))
                                .on_click(move |_, _, _| del())
                                .child(tr(lang, "Delete bot", "删除机器人"))
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            div()
                                .key("bot-save-btn")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .active(|s| s.opacity(0.74))
                                .on_click(move |_, _, _| on_save())
                                .child(if p.is_new {
                                    tr(lang, "Create", "创建")
                                } else {
                                    tr(lang, "Save", "保存")
                                }),
                        ),
                ),
        ));
    modal_backdrop_fade("bot-editor-backdrop-fade", backdrop)
}

// =========================================================================
// New Session Picker (Alma `hdnc_picker`)
// =========================================================================

/// What a new session can run: the installed agents, then a plain shell.
pub fn launchable_agents(installed: &[String]) -> Vec<String> {
    let mut agents: Vec<String> = if installed.is_empty() {
        ["omp", "claude", "codex", "pi", "grok"].map(str::to_string).to_vec()
    } else {
        installed.iter().filter(|a| *a != "shell").cloned().collect()
    };
    agents.push("shell".to_string());
    agents
}

pub struct NewChatModalProps<'a> {
    pub agents: &'a [String],
    pub selected: usize,
    pub folder: &'a str,
    /// There are other folders to step to.
    pub many_folders: bool,
    pub viewport_h: f32,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_highlight: Arc<dyn Fn(usize) + 'static>,
    pub on_step_folder: Arc<dyn Fn(isize) + 'static>,
    pub on_browse_folder: Arc<dyn Fn() + 'static>,
    pub on_launch: Arc<dyn Fn(usize) + 'static>,
}

pub fn render_new_chat_modal(p: NewChatModalProps<'_>) -> AnyElement {
    let (th, lang) = (p.theme, p.lang);
    let folder_name = if dirs::home_dir().is_some_and(|h| h.as_os_str() == p.folder) {
        "~"
    } else {
        p.folder.rsplit('/').find(|s| !s.is_empty()).unwrap_or("/")
    };

    let chevron = |id: &'static str, icon: &'static str, dir: isize| {
        let step = p.on_step_folder.clone();
        div()
            .key(id)
            .size(px(22.0))
            .flex_shrink_0()
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(th.hover))
            .on_click(move |_, _, _| step(dir))
            .child(svg_icon(icon, 13.0, th.muted_fg))
    };
    let on_browse = p.on_browse_folder.clone();
    let header = div()
        .h(px(42.0))
        .pl(px(13.0))
        .pr(px(8.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .flex_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(tr(lang, "New session", "新建会话")),
        )
        .when(p.many_folders, |d| d.child(chevron("new-ws-prev", "icons/chevron-left.svg", -1)))
        .child(
            div()
                .key("new-ws")
                .h(px(22.0))
                .px(px(6.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .tooltip(tooltip_view(tr(lang, "Choose a folder", "选择文件夹"), None, th))
                .on_click(move |_, _, _| on_browse())
                .child(svg_icon("icons/folder.svg", 12.0, th.muted_fg))
                .child(
                    div()
                        .max_w(px(180.0))
                        .text_size(px(12.0))
                        .text_color(th.muted_fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(folder_name.to_string()),
                ),
        )
        .when(p.many_folders, |d| d.child(chevron("new-ws-next", "icons/chevron-right.svg", 1)));

    let mut rows = div().p(px(5.0)).flex().flex_col();
    for (i, agent) in p.agents.iter().enumerate() {
        let on = i == p.selected;
        let is_shell = agent == "shell";
        let (highlight, launch) = (p.on_highlight.clone(), p.on_launch.clone());
        if is_shell && i > 0 {
            rows = rows.child(
                div().h(px(1.0)).my(px(3.0)).mx(px(5.0)).bg(with_alpha(th.divider, 0.65)),
            );
        }
        rows = rows.child(
            div()
                .key(SharedString::from(format!("new-ag-{agent}")))
                .h(px(34.0))
                .px(px(10.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .cursor(CursorStyle::PointingHand)
                .when(on, |d| d.bg(th.selected))
                // Only a moving pointer picks a row, not one that happens to rest where it opens.
                .on_mouse_move(move |_, _, _| {
                    if !on {
                        highlight(i);
                    }
                })
                .on_click(move |_, _, _| launch(i))
                .child(crate::sidebar::render_agent_mark(agent, true, 16.0, th))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(if is_shell {
                            tr(lang, "Terminal", "终端").to_string()
                        } else {
                            agent.clone()
                        }),
                )
                .when(i < 9, |d| {
                    d.child(
                        div()
                            .text_size(px(11.0))
                            .font_family("JetBrainsMono Nerd Font Mono")
                            .text_color(with_alpha(th.muted_fg, if on { 1.0 } else { 0.55 }))
                            .child((i + 1).to_string()),
                    )
                }),
        );
    }

    let hint = |key: &'static str, text: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(
                div()
                    .px(px(5.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(with_alpha(th.border, 0.6))
                    .text_size(px(10.0))
                    .font_family("JetBrainsMono Nerd Font Mono")
                    .child(key),
            )
            .child(text)
    };
    let footer = div()
        .px(px(12.0))
        .py(px(8.0))
        .border_t_1()
        .border_color(th.divider)
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(11.0))
        .text_color(with_alpha(th.muted_fg, 0.8))
        .child(hint("↑↓", tr(lang, "navigate", "选择")))
        .when(p.many_folders, |d| d.child(hint("←→", tr(lang, "folder", "文件夹"))))
        .child(hint("↵", tr(lang, "start", "启动")))
        .child(hint("esc", tr(lang, "close", "关闭")));

    let on_close = p.on_close.clone();
    let backdrop = div()
        .key("new-chat-bg")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.20))
        .flex()
        .justify_center()
        .items_start()
        .pt(px(p.viewport_h * 0.2))
        .on_click(move |_, _, _| on_close())
        .child(popover_entrance(
            "new-chat-pop",
            div()
                .key("new-chat-card")
                .w(px(400.0))
                .rounded(px(12.0))
                .overflow_hidden()
                .bg(th.popover)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(header)
                .child(div().h(px(1.0)).bg(th.divider))
                .child(rows)
                .child(footer),
        ));
    modal_backdrop_fade("new-chat-backdrop-fade", backdrop)
}

// =========================================================================
// Closing a session
// =========================================================================

pub struct CloseSessionProps<'a> {
    pub title: &'a str,
    pub working: bool,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_cancel: Arc<dyn Fn() + 'static>,
    pub on_confirm: Arc<dyn Fn() + 'static>,
}

pub fn render_close_session_modal(p: CloseSessionProps<'_>) -> AnyElement {
    let th = p.theme;
    let lang = p.lang;
    let (on_cancel, on_cancel_bg, on_confirm) = (p.on_cancel.clone(), p.on_cancel, p.on_confirm);
    let button = |id: &'static str| {
        div()
            .key(id)
            .px(px(14.0))
            .py(px(6.5))
            .rounded(px(8.0))
            .cursor(CursorStyle::PointingHand)
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .active(|s| s.opacity(0.74))
    };
    let backdrop = div()
        .key("close-session-bg")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.50))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, _, _| on_cancel_bg())
        .child(modal_card_glide(
            "close-session-glide",
            div()
                .key("close-session-card")
                .w(px(360.0))
                .rounded(px(14.0))
                .bg(th.popover)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(th.fg)
                        .child(tr(lang, "Close this session?", "关闭这个会话？")),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(th.fg)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(p.title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(if p.working { th.warning } else { th.muted_fg })
                        .child(if p.working {
                            tr(
                                lang,
                                "It is still working. Closing stops it right away.",
                                "它还在运行，关闭会立即中断。",
                            )
                        } else {
                            tr(lang, "This ends its terminal.", "关闭后它的终端会结束。")
                        }),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            button("close-session-cancel")
                                .text_color(th.fg)
                                .bg(th.muted)
                                .hover(move |s| s.bg(th.hover))
                                .on_click(move |_, _, _| on_cancel())
                                .child(tr(lang, "Cancel", "取消")),
                        )
                        .child(
                            button("close-session-confirm")
                                .text_color(gpui::white())
                                .bg(th.danger)
                                .on_click(move |_, _, _| on_confirm())
                                .child(tr(lang, "Close", "关闭")),
                        ),
                ),
        ));
    modal_backdrop_fade("close-session-backdrop-fade", backdrop)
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
    SideChat,
    GroupByWorkspace,
    MarkAllRead,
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
                    .key(SharedString::from(format!("pal-item-{idx}-{}", item.id)))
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
        .key("command-palette-card")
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
        .key("command-palette-bg")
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
