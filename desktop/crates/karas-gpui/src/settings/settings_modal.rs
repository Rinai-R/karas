//! Karas settings, bot editor, new session launcher and command palette modals.
//!
//! Settings are grouped cards on pages that slide in from the side they lead to:
//! - Home: appearance, theme, language, and the way to everything else.
//! - Window & fonts, which leads to the background image, Conversation, and the font list both
//!   lead to.
//! - Theme, Dictation, Remote control (in `remote_page`), Shortcuts, Config (`settings.jsonc` with its
//!   version history), About.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, CursorStyle, Div, Entity, FontWeight, Hsla, MouseButton, Pixels,
    SharedString, Window, canvas, div, fill, hsla, point, prelude::*, px, uniform_list,
};
use karas_core::bots::workspace::{BOT_COLORS, BOT_MASCOTS, KarasBot};
use karas_core::cli::topic_cli::agent_name;
use karas_core::herdr::core_setup::is_ours;
use karas_core::remote::computers::Computer;
use karas_core::system::config::{BackgroundImage, KarasConfig, THEME_PRESETS, ThemePreset, VersionRow, settings_path_label};
use karas_core::system::i18n::{Lang, tr};

use crate::app::core_host::CoreHost;
use crate::app::remote::{RemoteAct, RemoteState};
use crate::app::updates::Update;
use crate::command::{COMMANDS, Command};
use crate::settings::remote_page::render_remote_page;
use crate::ui::avatar::render_bot_avatar;
use crate::ui::backdrop::paint_around;
use crate::ui::background::{Drag, Laid};
use crate::ui::components::{KarasTextInput, floating, menu_row, svg_icon};
use crate::ui::dialog::{dialog, folder_field, form_footer, input_field, label, labelled, scrolled};
use crate::ui::mark::Key;
use crate::ui::mascot::corner;
use crate::ui::motion::{
    Reveal, SegmentedItem, modal_backdrop_fade, modal_card_glide,
    segmented_pill_control, slide_page_entrance, spring_width, toggle_switch, tooltip_view,
};
use crate::ui::theme::{KarasTheme, font_family, hex_to_hsla, resolve_terminal_font, with_alpha};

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
    Background,
    Chat,
    Font(FontSlot),
    Skills,
    Dictation,
    Remote,
    Shortcuts,
    Config,
    About,
}

impl SettingsPage {
    /// Where the back button leads.
    fn parent(self) -> Self {
        match self {
            Self::Font(FontSlot::Chat) => Self::Chat,
            Self::Font(_) | Self::Background => Self::Layout,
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
    pub on_update_core: Arc<dyn Fn() + 'static>,
    pub on_update: Arc<dyn Fn() + 'static>,
    /// Takes a picture for the background, or asks for one.
    pub on_background: Arc<dyn Fn(Option<PathBuf>) + 'static>,
    pub on_background_drag: Arc<dyn Fn(Drag) + 'static>,
    pub on_remote: Arc<dyn Fn(RemoteAct) + 'static>,
}

/// The window's background as it is now.
pub struct BackgroundPreview {
    pub laid: Option<Laid>,
    pub missing: bool,
    pub dragging: bool,
    pub ground: Hsla,
    pub main: Hsla,
}

pub struct SettingsModalProps<'a> {
    pub cfg: &'a KarasConfig,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub page: SettingsPage,
    pub page_seq: u64,
    pub page_dir: f32,
    pub versions_open: bool,
    /// They are open, or still folding away.
    pub versions_shown: bool,
    pub jsonc_input: Entity<KarasTextInput>,
    pub jsonc_error: Option<&'a str>,
    pub jsonc_saved_flash: bool,
    pub history: &'a [VersionRow],
    pub core: &'a CoreHost,
    /// Empty while it isn't running.
    pub core_version: &'a str,
    pub update: &'a Update,
    pub background: BackgroundPreview,
    pub fonts: &'a Rc<[String]>,
    pub font_search: Entity<KarasTextInput>,
    pub font_query: &'a str,
    pub remote: &'a RemoteState,
    pub remote_summary: String,
    /// What is typed as the digits the phone shows.
    pub remote_digits: &'a str,
    pub has_remote_address: bool,
    /// Those of the sessions in the sidebar.
    pub addresses: Vec<&'a str>,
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
        SettingsPage::Background => tr(lang, "Background image", "背景图片"),
        SettingsPage::Chat => tr(lang, "Conversation", "对话"),
        SettingsPage::Font(FontSlot::Ui) => tr(lang, "Interface font", "界面字体"),
        SettingsPage::Font(FontSlot::Chat) => tr(lang, "Conversation font", "对话字体"),
        SettingsPage::Font(FontSlot::Terminal) => tr(lang, "Terminal and code font", "终端和代码字体"),
        SettingsPage::Skills => tr(lang, "Skills", "技能"),
        SettingsPage::Dictation => tr(lang, "Dictation", "语音听写"),
        SettingsPage::Remote => tr(lang, "Remote control", "远程控制"),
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

pub fn settings_group(th: KarasTheme) -> Div {
    div()
        .w_full()
        .rounded(px(10.0))
        .bg(th.group_bg())
        .flex()
        .flex_col()
        .overflow_hidden()
}

pub fn row_sep(th: KarasTheme) -> Div {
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
pub fn segmented_control<T: Clone + PartialEq + 'static>(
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

pub fn pill_btn(
    id: impl Into<SharedString>,
    th: KarasTheme,
    label: impl Into<SharedString>,
    active: bool,
    on_click: Arc<dyn Fn() + 'static>,
) -> gpui::Stateful<Div> {
    pill(id, th, active)
        .hover(move |s| s.bg(th.hover).text_color(th.fg))
        .on_click(move |_, _, _| on_click())
        .child(label.into())
}

/// Its look at rest, without what it says and does.
pub fn pill(id: impl Into<SharedString>, th: KarasTheme, active: bool) -> gpui::Stateful<Div> {
    div()
        .key(id.into())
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
                        .font_family(th.fonts.mono)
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
        SettingsPage::Background => render_background_page(&p),
        SettingsPage::Chat => render_chat_page(&p),
        SettingsPage::Font(slot) => render_font_page(&p, slot),
        SettingsPage::Skills => render_skills_page(&p),
        SettingsPage::Dictation => render_dictation_page(&p),
        SettingsPage::Remote => render_remote_page(&p),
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

    let card = floating(div().key("settings-modal-card"), 16.0, th)
        .max_h(px(640.0))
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

pub fn page_container() -> Div {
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
        if cfg.window.image.is_some() {
            tr(lang, "Background image", "背景图片")
        } else {
            material_label(lang, &cfg.window.material)
        },
        cfg.pane_gap
    );
    let voice_detail = if !cfg.voice.enabled {
        tr(lang, "Off", "已关闭")
    } else if cfg.voice.mode == "hold" {
        tr(lang, "Hold to talk", "按住说话")
    } else {
        tr(lang, "Tap to talk", "点击切换")
    };

    let e = &cfg.chat.expand;
    let unfolded = [e.thinking, e.read, e.edit, e.bash, e.other].into_iter().filter(|on| *on).count();
    let chat_detail = format!(
        "{}px · {}",
        cfg.chat.font_size,
        match unfolded {
            0 => tr(lang, "folded", "默认折叠"),
            5 => tr(lang, "unfolded", "默认展开"),
            _ => tr(lang, "partly unfolded", "部分展开"),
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
    let nav_remote = {
        let cb = p.cb.on_navigate.clone();
        Arc::new(move || cb(SettingsPage::Remote, 1.0))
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
            "set-nav-remote",
            th,
            tr(lang, "Remote control", "远程控制"),
            div()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(p.remote_summary.clone()),
            nav_remote,
        ))
        .child(row_sep(th))
        .child(nav_row(
            "set-nav-shortcuts",
            th,
            tr(lang, "Keyboard shortcuts", "快捷键"),
            kbd_badge(th, Command::Shortcuts.shortcut()),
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
                            .font_family(th.fonts.mono)
                            .text_color(th.muted_fg)
                            .child(settings_path_label()),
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

pub fn group_title(th: KarasTheme, label: &'static str) -> Div {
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

/// Colors to pick from for the sidebar and the main pane, as they are in a dark theme. The file
/// takes any other.
const PANE_COLORS: [(&str, &str, &str); 8] = [
    ("#000000", "Neutral", "无彩色"),
    ("#16213d", "Blue", "蓝"),
    ("#231a40", "Purple", "紫"),
    ("#35182b", "Pink", "粉"),
    ("#38211a", "Orange", "橙"),
    ("#262b14", "Lime", "黄绿"),
    ("#12301f", "Green", "绿"),
    ("#0e2d34", "Teal", "青"),
];

/// A row of colors for one of the panes; the first gives it back the theme's, `plain`.
fn color_row(
    id: &'static str,
    p: &SettingsModalProps<'_>,
    label: &'static str,
    plain: Hsla,
    current: Option<&String>,
    set: fn(&mut KarasConfig, Option<String>),
) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let on_pick = p.edit_value(set);
    let listed = |color: &String| PANE_COLORS.iter().any(|(hex, ..)| hex.eq_ignore_ascii_case(color));
    let own = current.filter(|color| !listed(color));
    let choices = std::iter::once((None, tr(lang, "The theme's", "跟随主题")))
        .chain(PANE_COLORS.iter().map(|(hex, en, zh)| (Some(hex.to_string()), tr(lang, en, zh))))
        .chain(own.map(|color| (Some(color.clone()), tr(lang, "From the settings file", "配置文件里的颜色"))));
    let swatches: Vec<_> = choices
        .enumerate()
        .map(|(i, (color, name))| {
            let picked = match (&color, current) {
                (Some(color), Some(current)) => color.eq_ignore_ascii_case(current),
                (color, current) => color.is_none() && current.is_none(),
            };
            let fill = color.as_ref().map_or(plain, |c| th.readable_ground(hex_to_hsla(c)));
            let on_pick = on_pick.clone();
            div()
                .key(SharedString::from(format!("{id}-{i}")))
                .size(px(24.0))
                .p(px(2.0))
                .rounded_full()
                .border_2()
                .border_color(if picked { th.primary } else { with_alpha(th.primary, 0.0) })
                .cursor(CursorStyle::PointingHand)
                .tooltip(tooltip_view(name, None, th))
                .on_click(move |_, _, _| on_pick(color.clone()))
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .bg(fill)
                        .border_1()
                        .border_color(with_alpha(th.fg, 0.28)),
                )
        })
        .collect();
    setting_row(th, label, div().flex().items_center().gap(px(3.0)).children(swatches))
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
                        _ if cfg.window.image.is_some() => tr(
                            lang,
                            "The background image takes the desktop's place.",
                            "设了背景图片，不再透出桌面。",
                        ),
                        "sidebar" => tr(lang, "Only the sidebar shows a blurred desktop.", "只有侧栏透出模糊的桌面。"),
                        "frosted" => tr(lang, "The whole window is frosted, text areas least.", "整窗毛玻璃，正文区域透得最少。"),
                        "glass" => tr(lang, "The whole window lets more of the desktop through.", "整窗毛玻璃，透出更多桌面。"),
                        "glass-clear" => tr(lang, "The most see-through.", "透明度最高的一档。"),
                        _ => tr(lang, "No transparency.", "不透明。"),
                    }),
            ),
    );
    // With a picture they are on its page.
    if cfg.window.image.is_none() {
        if cfg.window.material != "none" {
            window = window.child(row_sep(th)).child(sidebar_opacity_row(p));
        }
        if !matches!(cfg.window.material.as_str(), "none" | "sidebar") {
            window = window.child(row_sep(th)).child(main_opacity_row(p));
        }
    }
    let shown = match cfg.window.image_for(th.dark) {
        Some(image) => file_name(&image.path),
        None => tr(lang, "None", "无").to_string(),
    };
    let nav = p.cb.on_navigate.clone();
    let window = window
        .child(row_sep(th))
        .child(nav_row(
            "set-nav-background",
            th,
            tr(lang, "Background image", "背景图片"),
            div()
                .max_w(px(230.0))
                .truncate()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(shown),
            Arc::new(move || nav(SettingsPage::Background, 1.0)),
        ))
        .child(row_sep(th))
        .child(color_row(
            "set-side-color",
            p,
            tr(lang, "Sidebar color", "侧边栏颜色"),
            th.sidebar_bg,
            cfg.window.sidebar_color.as_ref(),
            |c, color| c.window.sidebar_color = color,
        ))
        .child(row_sep(th))
        .child(color_row(
            "set-main-color",
            p,
            tr(lang, "Conversation color", "会话区颜色"),
            th.canvas_bg,
            cfg.window.main_color.as_ref(),
            |c, color| c.window.main_color = color,
        ))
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
        .child(font_row(p, FontSlot::Ui, tr(lang, "Font", "字体")));

    let terminal = settings_group(th)
        .child(font_row(p, FontSlot::Terminal, tr(lang, "Font (terminal and code)", "字体（终端和代码）")))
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

fn sidebar_opacity_row(p: &SettingsModalProps<'_>) -> Div {
    let step = |c: &mut KarasConfig, by: f64| {
        c.window.opacity = step_f(c.window.opacity, by, 0.35, 1.0);
    };
    stepper_row(
        "set-op",
        p.theme,
        tr(p.lang, "Sidebar opacity", "侧边栏不透明度"),
        format!("{:.0}%", p.cfg.window.opacity * 100.0),
        p.edit(move |c| step(c, -0.05)),
        p.edit(move |c| step(c, 0.05)),
    )
}

fn main_opacity_row(p: &SettingsModalProps<'_>) -> Div {
    let step = |c: &mut KarasConfig, by: f64| {
        c.window.main_opacity = Some(step_f(KarasTheme::main_cover(c), by, 0.35, 1.0));
    };
    stepper_row(
        "set-main-op",
        p.theme,
        tr(p.lang, "Conversation opacity", "会话区不透明度"),
        format!("{:.0}%", KarasTheme::main_cover(p.cfg) * 100.0),
        p.edit(move |c| step(c, -0.05)),
        p.edit(move |c| step(c, 0.05)),
    )
}

fn file_name(path: &str) -> String {
    let name = std::path::Path::new(path).file_name();
    name.map_or_else(|| path.to_string(), |name| name.to_string_lossy().into_owned())
}

/// The window in small, with its picture. Dragging moves the picture.
fn background_preview(p: &SettingsModalProps<'_>) -> impl IntoElement {
    let th = p.theme;
    let BackgroundPreview { laid, dragging, ground, main, .. } = &p.background;
    let (laid, dragging, ground, main) = (laid.clone(), *dragging, *ground, *main);
    let cover = KarasTheme::main_cover(p.cfg);
    let sidebar = p.cfg.sidebar.width as f32;
    let (on_start, on_drag) = (p.cb.on_background_drag.clone(), p.cb.on_background_drag.clone());
    let sticker = laid.clone().filter(Laid::is_sticker);
    let picture = laid.filter(|laid| !laid.is_sticker());
    // The window's size, and where it is drawn in small.
    let in_small = |bounds: Bounds<Pixels>, window: &Window| {
        let whole = window.viewport_size();
        let shrunk = (bounds.size.width / whole.width).min(bounds.size.height / whole.height);
        let own = whole.map(|side| side * shrunk);
        let at = bounds.origin + point((bounds.size.width - own.width) / 2.0, (bounds.size.height - own.height) / 2.0);
        (gpui::size(f32::from(whole.width), f32::from(whole.height)), Bounds::new(at, own))
    };
    let window_in_small = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (whole, bounds) = in_small(bounds, window);
            let shrunk = f32::from(bounds.size.width) / whole.width;
            let main_pane = Bounds::from_corners(
                bounds.origin + point(px(sidebar * shrunk), px(8.0 * shrunk)),
                bounds.bottom_right() - point(px(8.0 * shrunk), px(8.0 * shrunk)),
            );
            window.paint_quad(fill(bounds, with_alpha(ground, 1.0)));
            window.paint_quad(fill(main_pane, with_alpha(main, 1.0)).corner_radii(px(4.0)));
            if let Some(laid) = &picture {
                laid.paint(bounds, whole, window);
            }
            paint_around(bounds, &[main_pane], px(4.0), ground, window);
            window.paint_quad(fill(main_pane, main).corner_radii(px(4.0)));
            // As much text as it takes to see whether it can be read.
            let mut line = |x: Pixels, y: f32, width: f32, strength: f32| {
                let at = point(x, bounds.top() + px(y));
                let line = fill(Bounds::new(at, gpui::size(px(width), px(3.0))), with_alpha(th.fg, strength));
                window.paint_quad(line.corner_radii(px(1.5)));
            };
            for (i, share) in [0.5, 0.7, 0.6, 0.76, 0.44].into_iter().enumerate() {
                line(bounds.left() + px(9.0), 22.0 + i as f32 * 12.0, sidebar * shrunk * share, 0.55);
            }
            for (i, share) in [0.5, 0.62, 0.56, 0.3].into_iter().enumerate() {
                let width = f32::from(main_pane.size.width) * share;
                line(main_pane.left() + px(24.0), 28.0 + i as f32 * 11.0, width, 0.8);
            }
            if dragging {
                let on_move = on_drag.clone();
                window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, _| {
                    if phase.bubble() {
                        on_move(Drag::Move { to: ev.position, shrunk });
                    }
                });
                window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, _| {
                    if phase.bubble() {
                        on_drag(Drag::End);
                    }
                });
            }
        },
    );
    div()
        .key("set-bg-preview")
        .relative()
        .w_full()
        .h(px(212.0))
        .bg(with_alpha(th.fg, 0.04))
        .overflow_hidden()
        .cursor(if dragging { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            on_start(Drag::Start(ev.position));
        })
        .child(window_in_small.absolute().inset_0())
        .children(sticker.map(|laid| {
            let paint = canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let (whole, bounds) = in_small(bounds, window);
                    laid.paint(bounds, whole, window);
                },
            );
            div()
                .absolute()
                .inset_0()
                .opacity(Laid::sticker_opacity(cover))
                .child(paint.size_full())
        }))
}

fn render_background_page(p: &SettingsModalProps<'_>) -> Div {
    let (th, lang) = (p.theme, p.lang);
    let (pick, on_drop) = (p.cb.on_background.clone(), p.cb.on_background.clone());
    let pick: Arc<dyn Fn()> = Arc::new(move || pick(None));
    let page = page_container().key("set-bg-page").on_drop(move |files: &gpui::ExternalPaths, _, _| {
        if let Some(path) = files.paths().first() {
            on_drop(Some(path.clone()));
        }
    });
    let hint = |text: &'static str| div().text_size(px(11.5)).text_color(th.muted_fg).child(text);
    let Some(image) = p.cfg.window.image_for(th.dark) else {
        let empty = settings_group(th).child(
            div()
                .h(px(180.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(pill_btn("set-bg-pick", th, tr(lang, "Choose a picture…", "选择图片…"), true, pick))
                .child(hint(tr(
                    lang,
                    "Or drop one here. It is never stretched.",
                    "也可以把图片拖进来。不会被拉伸变形。",
                ))),
        );
        return div().child(page.child(empty));
    };

    /// Changes the picture shown now.
    fn change(p: &SettingsModalProps<'_>, f: fn(&mut BackgroundImage)) -> Arc<dyn Fn() + 'static> {
        let dark = p.theme.dark;
        p.edit(move |c| {
            if let Some(image) = c.window.image_for_mut(dark) {
                f(image);
            }
        })
    }
    let fits: Vec<(String, &'static str)> = [
        ("auto", tr(lang, "Auto", "自动")),
        ("cover", tr(lang, "Fill", "填满")),
        ("contain", tr(lang, "Whole", "完整")),
        ("corner", tr(lang, "Corner", "角落")),
        ("tile", tr(lang, "Tile", "平铺")),
        ("mirror", tr(lang, "Mirror", "镜像")),
    ]
    .map(|(fit, label)| (fit.to_string(), label))
    .into();
    let (dark, on_edit) = (th.dark, p.cb.on_edit.clone());
    let on_fit: Arc<dyn Fn(String)> = Arc::new(move |fit| {
        on_edit(Box::new(move |c| {
            if let Some(image) = c.window.image_for_mut(dark) {
                // Where one lay means nothing for another way to lay it.
                *image = BackgroundImage { fit, x: None, y: None, zoom: 1.0, ..image.clone() };
            }
        }));
    });
    let about = if p.background.missing {
        tr(lang, "This picture can't be read. It may have been moved.", "读不到这张图片，可能被移动或删除了。")
    } else {
        match image.fit.as_str() {
            "cover" => tr(lang, "Fills the window. Drag the picture to choose what stays in view.", "填满窗口。拖动预览里的图片，选要留下的部分。"),
            "contain" => tr(lang, "Shows all of it, and itself out of focus around it.", "完整显示，空出来的地方用虚化的同一张图补上。"),
            "corner" => tr(lang, "In a corner, behind the text. Drag it anywhere.", "贴在文字后面的一角，可以拖到任何位置。"),
            "tile" => tr(lang, "Repeats it at its own size.", "按原大小重复排列。"),
            "mirror" => tr(lang, "Repeats it mirrored, so that no edges show.", "相邻两块互为镜像，看不出接缝。"),
            _ => tr(lang, "Laid out by its shape: cutouts in the corner, small ones as a pattern.", "按图片决定：透明底放角落，小图平铺，竖图完整显示，其余填满。"),
        }
    };
    let look = settings_group(th).overflow_hidden().child(background_preview(p)).child(
        div()
            .py(px(10.0))
            .px(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(segmented_control("set-bg-fit", th, fits, &image.fit, Some(71.0), on_fit))
            .child(hint(about).when(p.background.missing, |d| d.text_color(th.danger))),
    );
    let corner = p.background.laid.as_ref().is_some_and(Laid::is_sticker);
    let adjust = settings_group(th)
        .child(stepper_row(
            "set-bg-zoom",
            th,
            tr(lang, "Zoom", "缩放"),
            format!("{:.0}%", image.zoom * 100.0),
            change(p, |image| image.zoom = step_f(image.zoom, -0.1, 0.25, 4.0)),
            change(p, |image| image.zoom = step_f(image.zoom, 0.1, 0.25, 4.0)),
        ))
        .child(row_sep(th))
        .child(stepper_row(
            "set-bg-blur",
            th,
            tr(lang, "Blur", "模糊"),
            image.blur.to_string(),
            change(p, |image| image.blur = step(image.blur, -4, 0, 60)),
            change(p, |image| image.blur = step(image.blur, 4, 0, 60)),
        ))
        .when(!corner, |d| d.child(row_sep(th)).child(sidebar_opacity_row(p)))
        .child(row_sep(th))
        .child(main_opacity_row(p))
        .child(row_sep(th))
        .child(switch_row(
            "set-bg-light",
            th,
            tr(lang, "Another one while light", "浅色外观用另一张"),
            Some(if p.cfg.window.light_image.is_some() && th.dark {
                tr(lang, "Choose it here while the window is light.", "切到浅色外观后，在这里选。")
            } else {
                tr(lang, "Dark and light each keep their own.", "深色和浅色各记各的。")
            }),
            p.cfg.window.light_image.is_some(),
            p.edit(|c| {
                c.window.light_image = match c.window.light_image {
                    Some(_) => None,
                    None => c.window.image.clone(),
                };
            }),
        ));
    let remove = p.edit(|c| (c.window.image, c.window.light_image) = (None, None));
    let foot = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(div().flex_1().min_w_0().truncate().child(
            div().text_size(px(12.0)).text_color(th.muted_fg).truncate().child(file_name(&image.path)),
        ))
        .child(pill_btn("set-bg-remove", th, tr(lang, "Remove", "移除"), false, remove))
        .child(pill_btn("set-bg-pick", th, tr(lang, "Choose another…", "换一张…"), true, pick));
    div().child(page.child(look).child(adjust).child(foot))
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

    /// Up to a month.
    const HOURS: [u32; 10] = [1, 3, 6, 12, 24, 48, 72, 168, 336, 720];
    let archive = p.cfg.archive;
    let after = match (archive.after_hours, lang) {
        (hours, Lang::Zh) if hours >= 48 && hours % 24 == 0 => format!("{} 天", hours / 24),
        (hours, Lang::Zh) => format!("{hours} 时"),
        (hours, _) if hours >= 48 && hours % 24 == 0 => format!("{} d", hours / 24),
        (hours, _) => format!("{hours} h"),
    };
    let shorter = |now: u32| HOURS.into_iter().rev().find(|hours| *hours < now).unwrap_or(now);
    let longer = |now: u32| HOURS.into_iter().find(|hours| *hours > now).unwrap_or(now);
    let mut archives = settings_group(th).child(switch_row(
        "set-archive",
        th,
        tr(lang, "Archive quiet ones", "自动归档"),
        Some(tr(
            lang,
            "Their agent is quit, and goes on when you write to them",
            "没有动静的会话会退出智能体并收起来，发消息就能继续",
        )),
        archive.enabled,
        p.edit(|c| c.archive.enabled = !c.archive.enabled),
    ));
    if archive.enabled {
        archives = archives.child(row_sep(th)).child(stepper_row(
            "set-archive-after",
            th,
            tr(lang, "After", "多久没有动静"),
            after,
            p.edit(move |c| c.archive.after_hours = shorter(c.archive.after_hours)),
            p.edit(move |c| c.archive.after_hours = longer(c.archive.after_hours)),
        ));
    }

    page_container()
        .child(group_title(th, tr(lang, "Conversation text", "对话文字")))
        .child(text)
        .child(group_title(th, tr(lang, "Unfolded by default", "默认展开")))
        .child(expand)
        .child(group_title(th, tr(lang, "Sessions of bots", "机器人的会话")))
        .child(archives)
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
/// turns out proportional is replaced by the bundled font when it is chosen.
pub fn looks_monospaced(name: &str) -> bool {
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

    let commands = COMMANDS.iter().map(|def| (def.title(lang), def.command.shortcut()));
    let rows = commands
        .filter(|(_, keys)| !keys.is_empty())
        .chain([(tr(lang, "Jump to a Session", "跳到某个会话"), "⌘1..9")]);

    let mut group = settings_group(th);
    for (idx, (label, keys)) in rows.enumerate() {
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
                .font_family(th.fonts.mono)
                .text_color(th.muted_fg)
                .child(settings_path_label()),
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

    // Collapsible Version History list with 1-click Restore
    let versions = p.versions_shown.then(|| {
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
                                .font_family(th.fonts.mono)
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
        div().pt(px(12.0)).child(ver_group).into_any_element()
    });
    let versions = Reveal::new("set-versions", p.versions_open, versions).quick();
    let mut page = page_container().child(div().w_full().child(toolbar).child(versions));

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

    let row = |label: &'static str| {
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
    };
    let value = |text: SharedString| {
        div().text_size(px(12.0)).text_color(th.muted_fg).child(text)
    };

    let version = format!("{} {}", karas_core::APP_NAME, karas_core::version());
    let version_row = row(tr(lang, "Version", "版本")).child(
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(value(version.into()))
            .children(p.update.text(lang).map(|text| value(text.into())))
            .children(p.update.action(lang).map(|label| {
                pill_btn("set-update", th, label, false, p.cb.on_update.clone())
            })),
    );
    let update_error = match p.update {
        Update::Failed(why) => Some(why.clone()),
        _ => None,
    };
    let failure = |why: String| {
        div().px(px(12.0)).pb(px(8.0)).text_size(px(11.5)).text_color(th.danger).child(why)
    };
    let core_text = match (p.core.busy, p.core_version) {
        (Some(job), _) => job.doing(lang).to_string(),
        (None, "") => tr(lang, "herdr-core isn't running", "herdr-core 未运行").to_string(),
        (None, version) => format!("herdr-core {version}"),
    };
    let can_update = p.core.busy.is_none() && !p.core_version.is_empty() && is_ours();
    let on_update = p.cb.on_update_core.clone();
    let core_row = row(tr(lang, "Sessions run in", "会话运行在")).child(
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(value(core_text.into()))
            .when(can_update, |d| {
                let label = tr(lang, "Update", "更新");
                d.child(
                    pill_btn("set-core-update", th, label, false, on_update).tooltip(tooltip_view(
                        tr(lang, "To the latest version. Sessions keep running.", "更新到最新版本，会话会继续运行。"),
                        None,
                        th,
                    )),
                )
            }),
    );

    let info_group = settings_group(th)
        .child(version_row)
        .children(update_error.map(failure))
        .child(row_sep(th))
        .child(switch_row(
            "set-updates",
            th,
            tr(lang, "Update by itself", "自动更新"),
            Some(tr(lang, "New versions start when Karas is next opened", "新版本会在下次打开 Karas 时启用")),
            p.cfg.updates,
            p.edit(|c| c.updates = !c.updates),
        ))
        .child(row_sep(th))
        .child(
            row(tr(lang, "Terminal Engine", "终端引擎"))
                .child(value("libghostty-vt 1.0.1 · Apple Metal".into())),
        )
        .child(row_sep(th))
        .child(core_row)
        .children(p.core.error.clone().map(failure))
        .child(row_sep(th))
        .child(
            row(tr(lang, "Config File", "配置文件")).child(
                value(settings_path_label().into()).font_family(th.fonts.mono),
            ),
        );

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
    /// It has a name, so it can be saved.
    pub ready: bool,
    pub name_input: Entity<KarasTextInput>,
    pub prompt_input: Entity<KarasTextInput>,
    /// What wakes it, once it is saved.
    pub triggers: Option<AnyElement>,
    pub most_height: Pixels,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub on_close: Arc<dyn Fn() + 'static>,
    pub on_pick_avatar: Arc<dyn Fn() + 'static>,
    pub on_set_preset: Arc<dyn Fn(String) + 'static>,
    pub on_set_color: Arc<dyn Fn(String) + 'static>,
    pub on_save: Arc<dyn Fn() + 'static>,
    pub on_delete: Option<Arc<dyn Fn() + 'static>>,
    /// If it has a memory.
    pub on_open_memory: Option<Arc<dyn Fn() + 'static>>,
}

pub fn render_bot_editor_modal(p: BotEditorProps<'_>) -> AnyElement {
    let th = p.theme;
    let lang = p.lang;
    let on_pick = p.on_pick_avatar.clone();
    let on_save = p.on_save.clone();
    let has_photo = p.draft.photo().is_some();

    const FACE: f32 = 34.0;
    // One of the avatars to choose from, ringed when it is the bot's.
    let choice = |id: SharedString, chosen: bool, face: AnyElement| {
        div()
            .key(id)
            .size(px(FACE + 6.0))
            .flex_shrink_0()
            .rounded(px(corner(FACE) + 3.0))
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
        render_bot_avatar(p.draft, FACE, th)
    } else {
        div()
            .size(px(FACE))
            .rounded(px(corner(FACE)))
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
    for id in BOT_MASCOTS {
        let preview = KarasBot {
            color: p.draft.color.clone(),
            mascot: id.to_string(),
            ..Default::default()
        };
        let on_set = p.on_set_preset.clone();
        faces.push(
            choice(
                format!("bot-pre-{id}").into(),
                !has_photo && p.draft.mascot == *id,
                render_bot_avatar(&preview, FACE, th),
            )
            .on_click(move |_, _, _| on_set(id.to_string())),
        );
    }

    let colors = BOT_COLORS.iter().map(|hex| {
        let chosen = p.draft.color == *hex || p.draft.color.is_empty() && *hex == BOT_COLORS[0];
        let on_set = p.on_set_color.clone();
        div()
            .key(SharedString::from(format!("bot-col-{hex}")))
            .size(px(24.0))
            .rounded_full()
            .border_2()
            .border_color(if chosen { th.primary } else { hsla(0.0, 0.0, 0.0, 0.0) })
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .when(!chosen, |d| d.hover(move |s| s.border_color(with_alpha(th.fg, 0.22))))
            .on_click(move |_, _, _| on_set(hex.to_string()))
            .child(
                div()
                    .size(px(16.0))
                    .rounded_full()
                    .bg(hex_to_hsla(hex))
                    // The darkest ones are close to the dialog's own color.
                    .border_1()
                    .border_color(with_alpha(th.fg, 0.18)),
            )
    });

    let mut body = vec![
        div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .child(render_bot_avatar(p.draft, 56.0, th))
            .child(
                labelled(tr(lang, "Name", "名称"), th, input_field("bot-name", &p.name_input, th))
                    .flex_1()
                    .min_w_0(),
            )
            .into_any_element(),
        labelled(
            tr(lang, "Avatar", "头像"),
            th,
            div().mx(px(-3.0)).flex().flex_wrap().gap(px(4.0)).children(faces),
        )
        .into_any_element(),
    ];
    // A picture covers it.
    if !has_photo {
        body.push(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(label(tr(lang, "Avatar background", "头像底色"), th))
                .child(div().flex().gap(px(4.0)).children(colors))
                .into_any_element(),
        );
    }
    body.push(
        labelled(
            tr(lang, "Instructions", "指令"),
            th,
            input_field("bot-prompt", &p.prompt_input, th).min_h(px(92.0)),
        )
        .child(
            div().text_size(px(11.5)).text_color(with_alpha(th.muted_fg, 0.8)).child(tr(
                lang,
                "Every session this bot starts follows them. Changes apply to new sessions.",
                "这个机器人新开的每个会话都会遵守。改动只对之后新开的会话生效。",
            )),
        )
        .into_any_element(),
    );
    body.extend(p.triggers);
    if let Some(open) = p.on_open_memory {
        body.push(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(14.0))
                .child(
                    div().flex_1().min_w_0().child(label(tr(lang, "Memory", "记忆"), th)).child(
                        div().mt(px(2.0)).text_size(px(11.5)).text_color(with_alpha(th.muted_fg, 0.8)).child(tr(
                            lang,
                            "Text files you can edit. Deleting the bot keeps them.",
                            "都是可以直接改的文本文件，删除机器人后仍会保留。",
                        )),
                    ),
                )
                .child(
                    div()
                        .key("bot-memory-open")
                        .flex_shrink_0()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(th.muted)
                        .border_1()
                        .border_color(th.border)
                        .cursor(CursorStyle::PointingHand)
                        .text_size(px(12.0))
                        .text_color(th.fg)
                        .hover(move |s| s.bg(th.hover))
                        .on_click(move |_, _, _| open())
                        .child(tr(lang, "Open folder", "打开文件夹")),
                )
                .into_any_element(),
        );
    }
    let delete = p.on_delete.map(|del| {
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
    });
    let (title, action) = if p.is_new {
        (tr(lang, "New bot", "新建机器人"), tr(lang, "Create", "创建"))
    } else {
        (tr(lang, "Edit bot", "编辑机器人"), tr(lang, "Save", "保存"))
    };
    let footer = form_footer(
        ("bot-cancel-btn", "bot-save-btn"),
        delete,
        action,
        p.ready,
        th,
        lang,
        p.on_close.clone(),
        move |_, _, _| on_save(),
    );
    let body = scrolled("bot-form", body, p.most_height);
    dialog("bot-modal", title, vec![body], footer, p.on_close, th)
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
    /// The others it can be started on, and the id of the one it will be.
    pub computers: &'a [Computer],
    pub on_computer: Option<&'a str>,
    pub on_pick_computer: Arc<dyn Fn(Option<String>) + 'static>,
    pub selected: usize,
    pub folder: &'a str,
    /// There are other folders to step to.
    pub many_folders: bool,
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

    let chevron = |id: &'static str, icon: &'static str, dir: isize| {
        let step = p.on_step_folder.clone();
        div()
            .key(id)
            .size(px(26.0))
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
    let folder = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .when(p.many_folders, |d| d.child(chevron("new-ws-prev", "icons/chevron-left.svg", -1)))
        .child(
            folder_field("new-ws", p.folder, th, lang, move |_, _, _| on_browse())
                .flex_1()
                .min_w_0(),
        )
        .when(p.many_folders, |d| d.child(chevron("new-ws-next", "icons/chevron-right.svg", 1)));

    let mut rows = div()
        .p(px(4.0))
        .rounded(px(10.0))
        .bg(th.group_bg())
        .flex()
        .flex_col();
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
                .child(crate::ui::avatar::render_agent_mark(agent, true, 16.0, th))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.0))
                        .text_color(th.fg)
                        .child(if is_shell {
                            tr(lang, "Terminal", "终端").to_string()
                        } else {
                            agent_name(agent)
                        }),
                )
                .when(i < 9, |d| {
                    d.child(
                        div()
                            .text_size(px(11.0))
                            .font_family(th.fonts.mono)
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
                    .font_family(th.fonts.mono)
                    .child(key),
            )
            .child(text)
    };
    let footer = div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(11.0))
        .text_color(with_alpha(th.muted_fg, 0.8))
        .child(hint("↑↓", tr(lang, "navigate", "选择")))
        .when(p.many_folders, |d| d.child(hint("←→", tr(lang, "folder", "文件夹"))))
        .when(!p.computers.is_empty(), |d| d.child(hint("⇥", tr(lang, "computer", "电脑"))))
        .child(hint("↵", tr(lang, "start", "启动")))
        .child(hint("esc", tr(lang, "close", "关闭")));

    let computers = (!p.computers.is_empty()).then(|| {
        let choice = |id: Option<&str>, name: &str| {
            let (pick, own) = (p.on_pick_computer.clone(), id.map(str::to_string));
            let key = format!("new-on-{}", id.unwrap_or("here"));
            pill_btn(key, th, name.to_string(), p.on_computer == id, Arc::new(move || pick(own.clone())))
        };
        let others = p.computers.iter().map(|computer| choice(Some(&computer.id), &computer.name));
        let all = div().flex().flex_wrap().gap(px(6.0)).child(choice(None, tr(lang, "This Mac", "本机")));
        labelled(tr(lang, "Computer", "电脑"), th, all.children(others)).into_any_element()
    });
    let body = computers.into_iter().chain([
        labelled(tr(lang, "Where does it work?", "在哪个文件夹里做"), th, folder).into_any_element(),
        labelled(tr(lang, "What to start", "启动什么"), th, rows).into_any_element(),
    ]);
    let body = body.collect();
    dialog("new-chat", tr(lang, "New session", "新建会话"), body, footer, p.on_close, th)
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
            floating(div().key("close-session-card"), 16.0, th)
                .w(px(360.0))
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
    Run(Command),
    SelectPane(String),
    SelectBot(String),
    ApplyTheme(String),
    /// By the id of its record.
    OpenArchived(String),
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub id: String,
    pub category: &'static str,
    pub title: String,
    pub subtitle: String,
    pub shortcut: Option<&'static str>,
    /// When it was last at work, where that is told.
    pub at: String,
    pub icon: &'static str,
    pub action: PaletteAction,
}

/// Case-insensitive fuzzy-prefix & substring matcher returning filtered items in relevance order.
pub fn filter_palette_items<'a>(items: &'a [PaletteItem], query: &str) -> Vec<&'a PaletteItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        // Archived sessions are found nowhere else.
        let all = items.iter().any(|item| matches!(item.action, PaletteAction::OpenArchived(_)));
        return items.iter().take(if all { usize::MAX } else { 24 }).collect();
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

/// Where the item at `idx` is among the rows of the palette, which heads each category.
pub fn palette_row(items: &[&PaletteItem], idx: usize) -> usize {
    let heads = items[..=idx].chunk_by(|a, b| a.category == b.category).count();
    if idx == 0 { 0 } else { idx + heads }
}

pub struct CommandPaletteProps<'a> {
    pub input: Entity<KarasTextInput>,
    pub scroll: gpui::ScrollHandle,
    pub items: &'a [&'a PaletteItem],
    pub selected_idx: usize,
    /// It lists archived sessions.
    pub archived: bool,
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
                .child(if p.archived {
                    tr(lang, "No matching session", "没有匹配的会话")
                } else {
                    tr(lang, "No matching commands or sessions", "无匹配的命令或会话")
                })
                .into_any_element(),
        );
    } else {
        let mut last_cat = "";
        for (idx, item) in p.items.iter().enumerate() {
            if item.category != last_cat {
                last_cat = item.category;
                rows.push(
                    div()
                        .flex_shrink_0()
                        .px(px(9.0))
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
                menu_row(SharedString::from(format!("pal-item-{idx}-{}", item.id)), active, th)
                    .flex_shrink_0()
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
                    .when(!item.at.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.0))
                                .text_color(with_alpha(th.muted_fg, 0.68))
                                .child(item.at.clone()),
                        )
                    })
                    .when_some(item.shortcut, |d, kb| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.5))
                                .py(px(1.5))
                                .rounded(px(4.5))
                                .bg(with_alpha(th.fg, if th.dark { 0.08 } else { 0.06 }))
                                .text_size(px(10.0))
                                .font_family(th.fonts.mono)
                                .text_color(th.muted_fg)
                                .child(kb),
                        )
                    })
                    .into_any_element(),
            );
        }
    }

    let card = floating(div().key("command-palette-card"), 16.0, th)
        .w(px(540.0))
        .max_h(px(480.0))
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
                        .font_family(th.fonts.mono)
                        .text_color(th.muted_fg)
                        .child("Esc"),
                ),
        )
        .child(
            div()
                .id("palette-list-scroll")
                .track_scroll(&p.scroll)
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
                .map(|d| match p.archived {
                    true => d.child(tr(lang, "↑↓ Navigate · ↵ Open · Esc Close", "↑↓ 选择 · ↵ 打开 · Esc 关闭")),
                    false => d
                        .child(tr(lang, "↑↓ Navigate · ↵ Run · Esc Close", "↑↓ 选择 · ↵ 执行 · Esc 关闭"))
                        .child(Command::Palette.shortcut()),
                }),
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
                at: String::new(),
                icon: "icons/settings.svg",
                action: PaletteAction::Run(Command::Settings),
            },
            PaletteItem {
                id: "2".into(),
                category: "Actions",
                title: "Split View".into(),
                subtitle: "chat terminal".into(),
                shortcut: Some("⌘\\"),
                at: String::new(),
                icon: "icons/columns-2.svg",
                action: PaletteAction::Run(Command::SplitView),
            },
            PaletteItem {
                id: "3".into(),
                category: "Themes",
                title: "Paper Light".into(),
                subtitle: "theme".into(),
                shortcut: None,
                at: String::new(),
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
